use axum::body::Body;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::app_links;
use crate::config::AppLinksConfig;
use crate::oauth::clients::{APP_CALLBACK_PATH, APP_CLAIMED_REDIRECT};

const FINGERPRINT: &str = "14:6D:E9:83:C5:73:06:50:D8:EE:B9:95:2F:34:FC:64:16:A0:83:42:E6:1D:BE:A8:8A:04:96:B2:3F:CF:44:E5";

fn configured() -> AppLinksConfig {
    serde_json::from_value(json!({
        "android": [{"package": "dev.stube.app", "sha256_fingerprints": [FINGERPRINT]}],
        "ios": [{"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"}],
    }))
    .unwrap()
}

async fn get(router: axum::Router, uri: &str) -> (StatusCode, http::HeaderMap, Value) {
    let response = router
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

#[tokio::test]
async fn assetlinks_lists_configured_fingerprints() {
    let router = app_links::router(Some(&configured()));
    let (status, headers, doc) = get(router, "/.well-known/assetlinks.json").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        doc,
        json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": "dev.stube.app",
                "sha256_cert_fingerprints": [FINGERPRINT],
            },
        }])
    );

    let (status, headers, doc) = get(app_links::router(None), "/.well-known/assetlinks.json").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(doc["type"], "urn:stube:problem:not-found");
}

#[tokio::test]
async fn aasa_names_app_callback_path() {
    let router = app_links::router(Some(&configured()));
    let (status, headers, doc) = get(router, "/.well-known/apple-app-site-association").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        doc,
        json!({"applinks": {"apps": [], "details": [{
            "appID": "ABCDE12345.dev.stube.app",
            "appIDs": ["ABCDE12345.dev.stube.app"],
            "paths": ["/oauth/app-callback"],
            "components": [{"/": "/oauth/app-callback"}],
        }]}})
    );
    assert!(APP_CLAIMED_REDIRECT.ends_with(APP_CALLBACK_PATH));

    let (status, _, doc) = get(
        app_links::router(None),
        "/.well-known/apple-app-site-association",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(doc["type"], "urn:stube:problem:not-found");

    // Only Android configured: the iOS file stays absent.
    let android_only: AppLinksConfig = serde_json::from_value(json!({
        "android": [{"package": "dev.stube.app", "sha256_fingerprints": [FINGERPRINT]}],
    }))
    .unwrap();
    let router = app_links::router(Some(&android_only));
    let (status, _, _) = get(router.clone(), "/.well-known/apple-app-site-association").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = get(router, "/.well-known/assetlinks.json").await;
    assert_eq!(status, StatusCode::OK);
}
