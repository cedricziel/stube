use axum::body::Body;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::app_links;
use crate::config::AppLinksConfig;
use crate::oauth::clients::{
    APP_CALLBACK_PATH, APP_CLAIMED_REDIRECT, APP_GENERAL_CALLBACK_PATH, APP_PHOTOS_CALLBACK_PATH,
};

const FINGERPRINT: &str = "14:6D:E9:83:C5:73:06:50:D8:EE:B9:95:2F:34:FC:64:16:A0:83:42:E6:1D:BE:A8:8A:04:96:B2:3F:CF:44:E5";

fn configured() -> AppLinksConfig {
    serde_json::from_value(json!({"app": [{
        "callback_path": APP_CALLBACK_PATH,
        "android": {"package": "dev.stube.app", "sha256_fingerprints": [FINGERPRINT]},
        "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"},
    }]}))
    .unwrap()
}

/// The two store apps, each on its own callback path.
fn both_apps() -> AppLinksConfig {
    serde_json::from_value(json!({"app": [
        {
            "callback_path": APP_PHOTOS_CALLBACK_PATH,
            "android": {"package": "dev.stube.photos", "sha256_fingerprints": [FINGERPRINT]},
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.photos"},
        },
        {
            "callback_path": APP_GENERAL_CALLBACK_PATH,
            "android": {"package": "dev.stube.general", "sha256_fingerprints": [FINGERPRINT]},
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.general"},
        },
    ]}))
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
        json!({
            "applinks": {"details": [{
                "appIDs": ["ABCDE12345.dev.stube.app"],
                "components": [{"/": "/oauth/app-callback"}],
            }]},
            "webcredentials": {"apps": ["ABCDE12345.dev.stube.app"]},
        })
    );
    assert!(APP_CLAIMED_REDIRECT.ends_with(APP_CALLBACK_PATH));

    let (status, _, doc) = get(
        app_links::router(None),
        "/.well-known/apple-app-site-association",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(doc["type"], "urn:stube:problem:not-found");

    // Only Android configured: the iOS file stays absent. The older
    // single-platform tables still work.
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

#[tokio::test]
async fn assetlinks_lists_both_apps() {
    let router = app_links::router(Some(&both_apps()));
    let (status, headers, doc) = get(router, "/.well-known/assetlinks.json").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        doc,
        json!([
            {
                "relation": ["delegate_permission/common.handle_all_urls"],
                "target": {
                    "namespace": "android_app",
                    "package_name": "dev.stube.photos",
                    "sha256_cert_fingerprints": [FINGERPRINT],
                },
            },
            {
                "relation": ["delegate_permission/common.handle_all_urls"],
                "target": {
                    "namespace": "android_app",
                    "package_name": "dev.stube.general",
                    "sha256_cert_fingerprints": [FINGERPRINT],
                },
            },
        ])
    );
}

#[tokio::test]
async fn aasa_maps_each_callback_path_to_one_app() {
    let router = app_links::router(Some(&both_apps()));
    let (status, _, doc) = get(router, "/.well-known/apple-app-site-association").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(
        doc,
        json!({
            "applinks": {"details": [
                {
                    "appIDs": ["ABCDE12345.dev.stube.photos"],
                    "components": [{"/": APP_PHOTOS_CALLBACK_PATH}],
                },
                {
                    "appIDs": ["ABCDE12345.dev.stube.general"],
                    "components": [{"/": APP_GENERAL_CALLBACK_PATH}],
                },
            ]},
            "webcredentials": {"apps": [
                "ABCDE12345.dev.stube.photos",
                "ABCDE12345.dev.stube.general",
            ]},
        })
    );
    // No path names both apps: the OS can deliver each code to one app only.
    let details = doc["applinks"]["details"].as_array().unwrap();
    let mut paths: Vec<&str> = details
        .iter()
        .map(|detail| detail["components"][0]["/"].as_str().unwrap())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), details.len());
}

/// `both_apps` with the given `deep_links` setting (`None`: key absent).
fn both_apps_with_deep_links(deep_links: Option<bool>) -> AppLinksConfig {
    let mut config = json!({"app": [
        {
            "callback_path": APP_PHOTOS_CALLBACK_PATH,
            "android": {"package": "dev.stube.photos", "sha256_fingerprints": [FINGERPRINT]},
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.photos"},
        },
        {
            "callback_path": APP_GENERAL_CALLBACK_PATH,
            "android": {"package": "dev.stube.general", "sha256_fingerprints": [FINGERPRINT]},
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.general"},
        },
    ]});
    if let Some(deep_links) = deep_links {
        config["deep_links"] = json!(deep_links);
    }
    serde_json::from_value(config).unwrap()
}

#[tokio::test]
async fn aasa_lists_app_paths_for_general_when_deep_links_on() {
    let router = app_links::router(Some(&both_apps_with_deep_links(Some(true))));
    let (status, _, doc) = get(router, "/.well-known/apple-app-site-association").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    // Only the General app gains `/app/*`; Photos keeps its callback path and
    // the callback paths stay in place.
    assert_eq!(
        doc["applinks"]["details"],
        json!([
            {
                "appIDs": ["ABCDE12345.dev.stube.photos"],
                "components": [{"/": APP_PHOTOS_CALLBACK_PATH}],
            },
            {
                "appIDs": ["ABCDE12345.dev.stube.general"],
                "components": [{"/": APP_GENERAL_CALLBACK_PATH}, {"/": "/app/*"}],
            },
        ])
    );
}

#[tokio::test]
async fn aasa_unchanged_without_deep_links() {
    let baseline = both_apps();
    let (_, _, expected) = get(
        app_links::router(Some(&baseline)),
        "/.well-known/apple-app-site-association",
    )
    .await;
    for setting in [None, Some(false)] {
        let router = app_links::router(Some(&both_apps_with_deep_links(setting)));
        let (status, _, doc) = get(router, "/.well-known/apple-app-site-association").await;
        assert_eq!(status, StatusCode::OK, "{doc}");
        assert_eq!(doc, expected, "deep_links = {setting:?}");
        assert!(!doc.to_string().contains("/app/"), "{doc}");
    }
}

#[tokio::test]
async fn assetlinks_unchanged_by_deep_links() {
    let (_, _, expected) = get(
        app_links::router(Some(&both_apps())),
        "/.well-known/assetlinks.json",
    )
    .await;
    let router = app_links::router(Some(&both_apps_with_deep_links(Some(true))));
    let (status, _, doc) = get(router, "/.well-known/assetlinks.json").await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc, expected);
}

#[tokio::test]
async fn deep_links_skip_ios_apps_that_are_not_the_general_app() {
    // The older single-app table claims the bare callback path and is not the
    // General app, so `deep_links` leaves its entry alone.
    let legacy: AppLinksConfig = serde_json::from_value(json!({
        "deep_links": true,
        "app": [{
            "callback_path": APP_GENERAL_CALLBACK_PATH,
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.general"},
        }],
        "ios": [{"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"}],
    }))
    .unwrap();
    let (_, _, doc) = get(
        app_links::router(Some(&legacy)),
        "/.well-known/apple-app-site-association",
    )
    .await;
    let details = doc["applinks"]["details"].as_array().unwrap();
    assert_eq!(details[0]["components"].as_array().unwrap().len(), 2);
    assert_eq!(
        details[1]["components"],
        json!([{"/": APP_CALLBACK_PATH}]),
        "{doc}"
    );
}

#[test]
fn deep_links_without_a_general_ios_app_are_refused() {
    for config in [
        // Photos only.
        json!({"deep_links": true, "app": [{
            "callback_path": APP_PHOTOS_CALLBACK_PATH,
            "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.photos"},
        }]}),
        // General on Android only: the Android file never carries paths.
        json!({"deep_links": true, "app": [{
            "callback_path": APP_GENERAL_CALLBACK_PATH,
            "android": {"package": "dev.stube.general", "sha256_fingerprints": [FINGERPRINT]},
        }]}),
    ] {
        let err = serde_json::from_value::<AppLinksConfig>(config).unwrap_err();
        assert!(err.to_string().contains("deep_links"), "{err}");
    }
}
