//! OAuth and `OpenID` Connect discovery: authorization-server metadata, the
//! JWK Set and protected-resource metadata for `/api`.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use axum::body::Body;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::Value;
use stube_identity::oauth::metadata;
use stube_identity::tokens::keys::SigningKeys;
use tower::ServiceExt;

use common::Fixture;

async fn get(router: &axum::Router, uri: &str) -> (StatusCode, http::HeaderMap, Value) {
    let response = router
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn router(fx: &Fixture) -> axum::Router {
    let keys = SigningKeys::new(fx.db().clone(), fx.sealer.clone(), fx.clock.clone());
    keys.rotate().await.unwrap();
    metadata::router(&common::authenticator::ORIGIN.parse().unwrap(), keys)
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn metadata_lists_s256_only_and_no_implicit() {
    let fx = Fixture::new().await;
    let router = router(&fx).await;

    for uri in [
        "/.well-known/oauth-authorization-server",
        "/.well-known/openid-configuration",
    ] {
        let (status, headers, doc) = get(&router, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        let preflight = router
            .clone()
            .oneshot(
                Request::options(uri)
                    .header(header::ORIGIN, "https://client.example")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                    .header(
                        header::ACCESS_CONTROL_REQUEST_HEADERS,
                        "mcp-protocol-version",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            preflight.status().is_success(),
            "{uri}: {}",
            preflight.status()
        );
        assert_eq!(
            preflight.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "*"
        );
        assert_eq!(doc["issuer"], "https://home.example", "{uri}");
        assert_eq!(strings(&doc["code_challenge_methods_supported"]), ["S256"]);
        assert_eq!(strings(&doc["response_types_supported"]), ["code"]);
        let grants = strings(&doc["grant_types_supported"]);
        for grant in [
            "authorization_code",
            "refresh_token",
            "urn:ietf:params:oauth:grant-type:token-exchange",
            "client_credentials",
        ] {
            assert!(grants.contains(&grant), "{uri}: {grant}");
        }
        assert!(
            !grants.contains(&"implicit") && !grants.contains(&"password"),
            "{uri}"
        );
        // Until people have a page to answer on.
        assert!(!grants.iter().any(|g| g.ends_with("device_code")), "{uri}");
        assert!(doc.get("device_authorization_endpoint").is_none(), "{uri}");
        assert_eq!(doc["client_id_metadata_document_supported"], true);
        assert_eq!(doc["authorization_response_iss_parameter_supported"], true);
        for (key, path) in [
            ("authorization_endpoint", "/oauth/authorize"),
            ("token_endpoint", "/oauth/token"),
            ("jwks_uri", "/oauth/jwks.json"),
            ("registration_endpoint", "/oauth/register"),
            ("revocation_endpoint", "/oauth/revoke"),
            ("introspection_endpoint", "/oauth/introspect"),
        ] {
            assert_eq!(
                doc[key],
                format!("https://home.example{path}"),
                "{uri}: {key}"
            );
        }
    }
}

#[tokio::test]
async fn id_token_algs_include_rs256() {
    let fx = Fixture::new().await;
    let router = router(&fx).await;

    let (_, _, doc) = get(&router, "/.well-known/openid-configuration").await;
    assert_eq!(
        strings(&doc["id_token_signing_alg_values_supported"]),
        ["RS256", "EdDSA"]
    );
    assert_eq!(
        strings(&doc["prompt_values_supported"]),
        ["none", "login", "consent"]
    );
    assert_eq!(strings(&doc["subject_types_supported"]), ["public"]);
    assert_eq!(
        doc["userinfo_endpoint"],
        "https://home.example/oauth/userinfo"
    );
    assert!(strings(&doc["scopes_supported"]).contains(&"openid"));

    // The JWK Set holds an RSA key to verify RS256 ID tokens.
    let (status, headers, jwks) = get(&router, "/oauth/jwks.json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/jwk-set+json");
    let algs: Vec<&str> = jwks["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["alg"].as_str().unwrap())
        .collect();
    assert!(
        algs.contains(&"RS256") && algs.contains(&"EdDSA"),
        "{algs:?}"
    );
}

#[tokio::test]
async fn api_resource_metadata_points_at_issuer() {
    let fx = Fixture::new().await;
    let router = router(&fx).await;

    // RFC 9728 §3.1: the well-known segment goes before the resource's path.
    let (status, _, _) = get(&router, "/.well-known/oauth-protected-resource").await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the origin itself is no resource"
    );
    {
        let uri = "/.well-known/oauth-protected-resource/api";
        let (status, _, doc) = get(&router, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(doc["resource"], "https://home.example/api");
        assert_eq!(
            strings(&doc["authorization_servers"]),
            ["https://home.example"]
        );
        assert_eq!(strings(&doc["bearer_methods_supported"]), ["header"]);
        assert!(strings(&doc["scopes_supported"]).contains(&"core:read"));
        assert!(!strings(&doc["scopes_supported"]).contains(&"instance:admin"));
    }
}

#[tokio::test]
async fn stube_discovery_has_oauth_links() {
    let links = metadata::discovery_links(&common::authenticator::ORIGIN.parse().unwrap());
    let links: Vec<(&str, String)> = links.iter().map(|(n, u)| (*n, u.to_string())).collect();
    assert_eq!(
        links,
        [
            (
                "oauth-authorization-server",
                "https://home.example/.well-known/oauth-authorization-server".to_owned()
            ),
            (
                "openid-configuration",
                "https://home.example/.well-known/openid-configuration".to_owned()
            ),
        ]
    );
}
