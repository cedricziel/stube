//! Dynamic client registration (RFC 7591) at `POST /oauth/register`, open
//! to anyone without an initial access token (the `oidc-provider` spec).
//!
//! Registered clients are `dynamic` (shown as unverified). Only the
//! `authorization_code`, `refresh_token` and device grants are accepted;
//! `client_credentials`, token exchange, `jwks_uri`/`jwks` and any
//! authentication method besides `none` and `client_secret_basic` are
//! refused with `invalid_client_metadata`. Every attempt counts towards
//! `dcr:ip` (10 per hour). Client-supplied URLs other than redirects
//! (`client_uri`, `logo_uri`, …) are ignored, so nothing a client claims
//! about itself is shown as fact.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use ipnet::IpNet;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use stube_sdk::problem::{CoreProblem, Problem};

use crate::authn::ip::{ForwardedHeader, client_ip};
use crate::authn::throttle::{Bucket, Throttle, ThrottleError, ip_key};
use crate::clock::Clock;
use crate::oauth::clients::{
    Clients, GRANT_AUTHORIZATION_CODE, GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN, NewDynamicClient,
};
use crate::oauth::redirect;

/// Largest registration body accepted.
const MAX_BODY: usize = 16 * 1024;
/// Most redirect URIs one client may register.
const MAX_REDIRECTS: usize = 10;
/// Longest accepted redirect URI, in bytes.
const MAX_REDIRECT_LEN: usize = 2000;
/// Longest accepted `client_name`, in characters.
const MAX_NAME_CHARS: usize = 100;
/// The name of a client that registered none.
const DEFAULT_NAME: &str = "Unnamed client";

/// How the endpoint finds the client IP (design.md §7).
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RegisterConfig {
    /// `server.trusted_proxies`.
    pub trusted_proxies: Vec<IpNet>,
    /// `identity.forwarded_header`.
    pub forwarded_header: ForwardedHeader,
}

impl RegisterConfig {
    /// Proxies trusted to name the client, and the header they write.
    #[must_use]
    pub fn new(trusted_proxies: Vec<IpNet>, forwarded_header: ForwardedHeader) -> Self {
        Self {
            trusted_proxies,
            forwarded_header,
        }
    }
}

#[derive(Clone)]
struct Registrar {
    clients: Clients,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    config: Arc<RegisterConfig>,
}

/// The `POST /oauth/register` route, callable from any origin (it carries
/// no credentials).
pub fn router(
    clients: Clients,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    config: RegisterConfig,
) -> Router {
    Router::new()
        .route("/oauth/register", post(register))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([http::Method::POST])
                .allow_headers([header::CONTENT_TYPE]),
        )
        .with_state(Registrar {
            clients,
            throttle,
            clock,
            config: Arc::new(config),
        })
}

/// The registration request; unknown members are ignored (RFC 7591 §2).
#[derive(Debug, Deserialize)]
struct Request {
    #[serde(default)]
    redirect_uris: Option<Vec<String>>,
    #[serde(default)]
    client_name: Option<String>,
    #[serde(default)]
    grant_types: Option<Vec<String>>,
    #[serde(default)]
    response_types: Option<Vec<String>>,
    #[serde(default)]
    token_endpoint_auth_method: Option<String>,
    #[serde(default)]
    id_token_signed_response_alg: Option<String>,
    #[serde(default)]
    jwks_uri: Option<IgnoredAny>,
    #[serde(default)]
    jwks: Option<IgnoredAny>,
}

/// An RFC 7591 §3.2.2 error.
#[derive(Debug)]
struct Refusal {
    error: &'static str,
    description: String,
}

fn metadata(description: impl Into<String>) -> Refusal {
    Refusal {
        error: "invalid_client_metadata",
        description: description.into(),
    }
}

fn redirect_refusal(description: impl Into<String>) -> Refusal {
    Refusal {
        error: "invalid_redirect_uri",
        description: description.into(),
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        no_store(
            StatusCode::BAD_REQUEST,
            &json!({"error": self.error, "error_description": self.description}),
        )
    }
}

fn no_store(status: StatusCode, body: &Value) -> Response {
    (
        status,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        body.to_string(),
    )
        .into_response()
}

async fn register(
    State(registrar): State<Registrar>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Response {
    let Some(Extension(ConnectInfo(peer))) = peer else {
        tracing::error!(
            "the listener records no client address (ConnectInfo); refusing a client registration"
        );
        return Problem::core(CoreProblem::Internal).into_response();
    };
    let ip = client_ip(
        peer.ip(),
        &headers,
        &registrar.config.trusted_proxies,
        registrar.config.forwarded_header,
    );
    // Counted before anything is evaluated, failures included.
    match registrar
        .throttle
        .reserve(Bucket::DcrIp, &ip_key(ip), registrar.clock.now())
        .await
    {
        Ok(_) => {}
        Err(ThrottleError::Limited(limited)) => return limited.problem().into_response(),
        Err(error) => {
            tracing::error!(%error, "could not count a client registration");
            return Problem::core(CoreProblem::Internal).into_response();
        }
    }
    let new = match body
        .map_err(|rejection| metadata(rejection.body_text()))
        .and_then(|Json(value)| {
            serde_json::from_value::<Request>(value).map_err(|e| metadata(e.to_string()))
        })
        .and_then(validate)
    {
        Ok(new) => new,
        Err(refusal) => return refusal.into_response(),
    };
    let alg = new.id_token_alg;
    match registrar.clients.register_dynamic(new).await {
        Ok((client, secret)) => {
            let mut doc = json!({
                "client_id": client.id,
                "client_id_issued_at": client.created_at.unix_timestamp(),
                "client_name": client.name,
                "redirect_uris": client.redirect_uris,
                "grant_types": client.grant_types,
                "response_types": response_types(&client.grant_types),
                "token_endpoint_auth_method": client.auth_method,
                "id_token_signed_response_alg": alg,
            });
            if let Some(secret) = secret {
                doc["client_secret"] = secret.expose().into();
                doc["client_secret_expires_at"] = 0.into();
            }
            no_store(StatusCode::CREATED, &doc)
        }
        Err(error) => {
            tracing::error!(%error, "could not register a client");
            Problem::core(CoreProblem::Internal).into_response()
        }
    }
}

fn response_types(grant_types: &[String]) -> Vec<&'static str> {
    if grant_types.iter().any(|g| g == GRANT_AUTHORIZATION_CODE) {
        vec!["code"]
    } else {
        Vec::new()
    }
}

/// Applies the registration rules to a parsed request.
fn validate(request: Request) -> Result<NewDynamicClient, Refusal> {
    if request.jwks_uri.is_some() || request.jwks.is_some() {
        return Err(metadata("jwks_uri and jwks are not supported"));
    }
    let confidential = match request
        .token_endpoint_auth_method
        .as_deref()
        .unwrap_or("client_secret_basic")
    {
        "none" => false,
        "client_secret_basic" => true,
        other => {
            return Err(metadata(format!(
                "token_endpoint_auth_method {other} is not supported; use none or client_secret_basic"
            )));
        }
    };
    let mut grant_types = Vec::new();
    for grant in request
        .grant_types
        .unwrap_or_else(|| vec![GRANT_AUTHORIZATION_CODE.to_owned()])
    {
        if ![
            GRANT_AUTHORIZATION_CODE,
            GRANT_REFRESH_TOKEN,
            GRANT_DEVICE_CODE,
        ]
        .contains(&grant.as_str())
        {
            return Err(metadata(format!("grant type {grant} is not supported")));
        }
        if !grant_types.contains(&grant) {
            grant_types.push(grant);
        }
    }
    let code_flow = grant_types.iter().any(|g| g == GRANT_AUTHORIZATION_CODE);
    if !code_flow && !grant_types.iter().any(|g| g == GRANT_DEVICE_CODE) {
        return Err(metadata(
            "grant_types must include authorization_code or the device grant",
        ));
    }
    if let Some(requested) = request.response_types {
        let allowed = response_types(&grant_types);
        if requested.iter().any(|r| !allowed.contains(&r.as_str())) {
            return Err(metadata(
                "response_types must be [\"code\"] with the authorization_code grant",
            ));
        }
    }
    let id_token_alg = match request.id_token_signed_response_alg.as_deref() {
        None | Some("RS256") => "RS256",
        Some("EdDSA") => "EdDSA",
        Some(other) => {
            return Err(metadata(format!(
                "id_token_signed_response_alg {other} is not supported; use RS256 or EdDSA"
            )));
        }
    };
    let redirect_uris = request.redirect_uris.unwrap_or_default();
    if code_flow && redirect_uris.is_empty() {
        return Err(redirect_refusal(
            "the authorization_code grant needs redirect_uris",
        ));
    }
    if redirect_uris.len() > MAX_REDIRECTS {
        return Err(redirect_refusal(format!(
            "at most {MAX_REDIRECTS} redirect_uris are allowed"
        )));
    }
    for uri in &redirect_uris {
        if uri.len() > MAX_REDIRECT_LEN {
            return Err(redirect_refusal("a redirect URI is too long"));
        }
        redirect::validate(uri).map_err(|e| redirect_refusal(format!("{uri}: {e}")))?;
    }
    let name = match request.client_name {
        None => DEFAULT_NAME.to_owned(),
        Some(name) => {
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > MAX_NAME_CHARS
                || name.chars().any(char::is_control)
            {
                return Err(metadata(format!(
                    "client_name must be 1 to {MAX_NAME_CHARS} printable characters"
                )));
            }
            name.to_owned()
        }
    };
    let mut new = NewDynamicClient::new(name, redirect_uris, grant_types);
    new.confidential = confidential;
    new.id_token_alg = id_token_alg;
    Ok(new)
}
