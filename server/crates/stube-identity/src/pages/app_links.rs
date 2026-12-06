//! The app-link association files (design.md §6) that let Android and iOS
//! deliver the claimed `stube-app` redirect only to the signed Stube apps.
//! Built once from `[identity.app_links]`; a platform that is not configured
//! answers 404 `not-found`.

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::json;
use stube_sdk::problem::{CoreProblem, Problem};

use crate::config::AppLinksConfig;

/// The path of the claimed redirect the apps handle.
pub const APP_CALLBACK_PATH: &str = "/oauth/app-callback";

/// `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association`
/// for `links` (404 for every platform when `None`).
pub fn router(links: Option<&AppLinksConfig>) -> Router {
    let android: Option<Arc<str>> = links.and_then(|l| l.android.as_ref()).map(|app| {
        json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": app.package,
                "sha256_cert_fingerprints": app.sha256_fingerprints,
            },
        }])
        .to_string()
        .into()
    });
    let ios: Option<Arc<str>> = links.and_then(|l| l.ios.as_ref()).map(|app| {
        json!({
            "applinks": {
                "details": [{
                    "appIDs": [app.app_id()],
                    "components": [{ "/": APP_CALLBACK_PATH }],
                }],
            },
        })
        .to_string()
        .into()
    });
    Router::new()
        .route(
            "/.well-known/assetlinks.json",
            get(move || {
                let doc = android.clone();
                async move { association(doc.as_deref()) }
            }),
        )
        .route(
            "/.well-known/apple-app-site-association",
            get(move || {
                let doc = ios.clone();
                async move { association(doc.as_deref()) }
            }),
        )
}

/// A served association file; the OSes fetch them without redirects and
/// accept only `application/json`.
fn association(doc: Option<&str>) -> Response {
    let Some(doc) = doc else {
        return Problem::core(CoreProblem::NotFound).into_response();
    };
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        doc.to_owned(),
    )
        .into_response()
}
