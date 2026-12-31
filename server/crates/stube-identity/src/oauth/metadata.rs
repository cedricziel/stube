//! Discovery documents: RFC 8414 authorization-server metadata, `OpenID`
//! Connect Discovery, RFC 9728 protected-resource metadata for `/api`, and
//! the JWK Set at `/oauth/jwks.json`. All are public, cacheable and allowed
//! cross-origin, so browser-based clients can discover the server.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use webauthn_rs::prelude::Url;

use stube_sdk::principal::UPLOAD_SCOPE;

use crate::tokens::keys::SigningKeys;

/// Scopes the core API understands; modules add their own in a later
/// change.
const CORE_SCOPES: &[&str] = &["core:read", "core:write", UPLOAD_SCOPE, "core:admin"];

/// The issuer: `public_url` without a trailing slash.
#[must_use]
pub fn issuer(public_url: &Url) -> String {
    public_url.as_str().trim_end_matches('/').to_owned()
}

fn endpoint(public_url: &Url, path: &str) -> String {
    format!("{}{path}", issuer(public_url))
}

/// RFC 8414 authorization-server metadata.
#[must_use]
pub fn authorization_server(public_url: &Url) -> Value {
    let mut scopes = vec![
        "openid",
        "profile",
        "email",
        "offline_access",
        "instance:admin",
    ];
    scopes.extend_from_slice(CORE_SCOPES);
    json!({
        "issuer": issuer(public_url),
        "authorization_endpoint": endpoint(public_url, "/oauth/authorize"),
        "token_endpoint": endpoint(public_url, "/oauth/token"),
        "jwks_uri": endpoint(public_url, "/oauth/jwks.json"),
        "registration_endpoint": endpoint(public_url, "/oauth/register"),
        "revocation_endpoint": endpoint(public_url, "/oauth/revoke"),
        "introspection_endpoint": endpoint(public_url, "/oauth/introspect"),
        "device_authorization_endpoint": endpoint(public_url, "/oauth/device_authorization"),
        "scopes_supported": scopes,
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": [
            "authorization_code",
            "refresh_token",
            "urn:ietf:params:oauth:grant-type:device_code",
            "urn:ietf:params:oauth:grant-type:token-exchange",
            "client_credentials",
        ],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_basic"],
        "revocation_endpoint_auth_methods_supported": ["none", "client_secret_basic"],
        "introspection_endpoint_auth_methods_supported": ["none", "client_secret_basic"],
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
        "client_id_metadata_document_supported": true,
        "prompt_values_supported": ["none", "login", "consent"],
    })
}

/// `OpenID` Connect Discovery metadata: the authorization-server metadata
/// plus the `OpenID` members.
#[must_use]
pub fn openid_configuration(public_url: &Url) -> Value {
    let mut doc = authorization_server(public_url);
    if let Value::Object(map) = &mut doc {
        map.insert(
            "userinfo_endpoint".into(),
            endpoint(public_url, "/oauth/userinfo").into(),
        );
        map.insert("subject_types_supported".into(), json!(["public"]));
        map.insert(
            "id_token_signing_alg_values_supported".into(),
            json!(["RS256", "EdDSA"]),
        );
        map.insert(
            "claims_supported".into(),
            json!([
                "iss",
                "sub",
                "aud",
                "exp",
                "iat",
                "auth_time",
                "nonce",
                "amr",
                "sid",
                "name",
                "preferred_username",
                "email",
                "email_verified",
                "household_name",
            ]),
        );
        map.insert("request_parameter_supported".into(), false.into());
        map.insert("request_uri_parameter_supported".into(), false.into());
        map.insert("claims_parameter_supported".into(), false.into());
    }
    doc
}

/// RFC 9728 protected-resource metadata for the core API at
/// `<public_url>/api`, served at `/.well-known/oauth-protected-resource/api`
/// (RFC 9728 §3.1: the well-known segment goes before the resource's path,
/// and `resource` must equal the identifier the URL was built from).
#[must_use]
pub fn api_resource(public_url: &Url) -> Value {
    json!({
        "resource": endpoint(public_url, "/api"),
        "authorization_servers": [issuer(public_url)],
        "scopes_supported": CORE_SCOPES,
        "bearer_methods_supported": ["header"],
        "resource_name": "Stube API",
    })
}

/// The `links` identity adds to `/.well-known/stube`.
#[must_use]
pub fn discovery_links(public_url: &Url) -> Vec<(&'static str, Url)> {
    ["oauth-authorization-server", "openid-configuration"]
        .into_iter()
        .filter_map(|name| {
            public_url
                .join(&format!("/.well-known/{name}"))
                .ok()
                .map(|url| (name, url))
        })
        .collect()
}

#[derive(Clone)]
struct Docs {
    authorization_server: Value,
    openid_configuration: Value,
    api_resource: Value,
    keys: SigningKeys,
}

/// The discovery routes and the JWK Set for the instance at `public_url`.
pub fn router(public_url: &Url, keys: SigningKeys) -> Router {
    let docs = Docs {
        authorization_server: authorization_server(public_url),
        openid_configuration: openid_configuration(public_url),
        api_resource: api_resource(public_url),
        keys,
    };
    Router::new()
        .route(
            "/.well-known/oauth-authorization-server",
            get(|State(d): State<Docs>| async move {
                public_json(d.authorization_server.to_string(), "application/json")
            }),
        )
        .route(
            "/.well-known/openid-configuration",
            get(|State(d): State<Docs>| async move {
                public_json(d.openid_configuration.to_string(), "application/json")
            }),
        )
        .route(
            "/.well-known/oauth-protected-resource/api",
            get(|State(d): State<Docs>| async move {
                public_json(d.api_resource.to_string(), "application/json")
            }),
        )
        .route("/oauth/jwks.json", get(jwks))
        .with_state(docs)
        // Readable from any origin, preflights included.
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([http::Method::GET, http::Method::HEAD])
                .allow_headers(tower_http::cors::Any),
        )
}

/// A public, cacheable JSON document readable from any origin.
pub(crate) fn public_json(
    body: impl Into<axum::body::Body>,
    content_type: &'static str,
) -> Response {
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        body.into(),
    )
        .into_response()
}

/// The JWK Set. Keys are published 24 hours before use, so an hour of
/// caching never hides a key a token carries.
async fn jwks(State(docs): State<Docs>) -> Response {
    match docs.keys.jwks().await {
        Ok(jwks) => public_json(jwks.to_string(), "application/jwk-set+json"),
        Err(error) => {
            tracing::error!(%error, "could not read the JWK Set");
            stube_sdk::problem::Problem::core(stube_sdk::problem::CoreProblem::Internal)
                .into_response()
        }
    }
}
