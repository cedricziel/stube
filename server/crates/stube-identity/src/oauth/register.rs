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

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use stube_sdk::problem::{CoreProblem, Problem};

use crate::authn::ip::ClientIpConfig;
use crate::authn::throttle::{Bucket, Throttle, ThrottleError, ip_key};
use crate::clock::Clock;
use crate::oauth::clients::{
    AUTH_CLIENT_SECRET_BASIC, AUTH_NONE, Clients, GRANT_AUTHORIZATION_CODE, GRANT_DEVICE_CODE,
    GRANT_REFRESH_TOKEN, NewDynamicClient,
};
use crate::oauth::redirect;
use crate::tokens::keys::KeyAlg;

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

#[derive(Clone)]
struct Registrar {
    clients: Clients,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    client_ip: Arc<ClientIpConfig>,
}

/// The `POST /oauth/register` route, callable from any origin (it carries
/// no credentials).
pub fn router(
    clients: Clients,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
    client_ip: ClientIpConfig,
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
            client_ip: Arc::new(client_ip),
        })
}

/// The registration request; unknown members are ignored (RFC 7591 §2).
#[derive(Debug, Deserialize)]
pub(crate) struct Request {
    redirect_uris: Option<Vec<String>>,
    client_name: Option<String>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
    pub(crate) token_endpoint_auth_method: Option<String>,
    id_token_signed_response_alg: Option<String>,
    jwks_uri: Option<IgnoredAny>,
    jwks: Option<IgnoredAny>,
}

/// The `error` of an RFC 7591 §3.2.2 response.
#[derive(Debug, Clone, Copy)]
enum ErrorCode {
    ClientMetadata,
    RedirectUri,
}

/// An RFC 7591 §3.2.2 error.
#[derive(Debug)]
pub(crate) struct Refusal {
    code: ErrorCode,
    description: String,
}

fn metadata(description: impl Into<String>) -> Refusal {
    Refusal {
        code: ErrorCode::ClientMetadata,
        description: description.into(),
    }
}

fn redirect_refusal(description: impl Into<String>) -> Refusal {
    Refusal {
        code: ErrorCode::RedirectUri,
        description: description.into(),
    }
}

impl Refusal {
    /// What is wrong with the metadata.
    pub(crate) fn description(&self) -> &str {
        &self.description
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        no_store(
            StatusCode::BAD_REQUEST,
            &json!({
                "error": match self.code {
                    ErrorCode::ClientMetadata => "invalid_client_metadata",
                    ErrorCode::RedirectUri => "invalid_redirect_uri",
                },
                "error_description": self.description,
            }),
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
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        body.to_string(),
    )
        .into_response()
}

async fn register(
    State(registrar): State<Registrar>,
    extensions: http::Extensions,
    headers: HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> Response {
    let Some(ip) = registrar.client_ip.resolve(&extensions, &headers) else {
        return Problem::core(CoreProblem::Internal).into_response();
    };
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
    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection @ (JsonRejection::JsonDataError(_) | JsonRejection::JsonSyntaxError(_))) => {
            return metadata(rejection.body_text()).into_response();
        }
        // Too large or not JSON at all: the transport status (413, 415).
        Err(rejection) => return rejection.into_response(),
    };
    let new = match validate(request) {
        Ok(new) => new,
        Err(refusal) => return refusal.into_response(),
    };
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
                "id_token_signed_response_alg": client.id_token_alg.as_str(),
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

/// Characters that render invisibly or reorder text (Unicode Cc, the Cf
/// format and bidi controls, and the Zl/Zp separators), refused in names
/// so a name shows as it is stored.
fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

fn response_types(grant_types: &[String]) -> Vec<&'static str> {
    if grant_types.iter().any(|g| g == GRANT_AUTHORIZATION_CODE) {
        vec!["code"]
    } else {
        Vec::new()
    }
}

/// Applies the registration rules to a parsed request.
pub(crate) fn validate(request: Request) -> Result<NewDynamicClient, Refusal> {
    if request.jwks_uri.is_some() || request.jwks.is_some() {
        return Err(metadata("jwks_uri and jwks are not supported"));
    }
    // RFC 7591 §2: the default method is client_secret_basic.
    let auth_method = match request
        .token_endpoint_auth_method
        .as_deref()
        .unwrap_or(AUTH_CLIENT_SECRET_BASIC)
    {
        AUTH_NONE => AUTH_NONE,
        AUTH_CLIENT_SECRET_BASIC => AUTH_CLIENT_SECRET_BASIC,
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
        // The registered value must be the one the grants imply (RFC 7591 §2).
        if requested.len() != allowed.len()
            || requested.iter().any(|r| !allowed.contains(&r.as_str()))
        {
            return Err(metadata(
                "response_types must be [\"code\"] with the authorization_code grant",
            ));
        }
    }
    let id_token_alg = match request.id_token_signed_response_alg.as_deref() {
        None => KeyAlg::RS256,
        Some(alg) => KeyAlg::from_jose(alg).ok_or_else(|| {
            metadata(format!(
                "id_token_signed_response_alg {alg} is not supported; use RS256 or EdDSA"
            ))
        })?,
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
                || name.chars().any(hides_text)
            {
                return Err(metadata(format!(
                    "client_name must be 1 to {MAX_NAME_CHARS} printable characters"
                )));
            }
            name.to_owned()
        }
    };
    Ok(NewDynamicClient {
        name,
        redirect_uris,
        grant_types,
        auth_method,
        id_token_alg,
    })
}
