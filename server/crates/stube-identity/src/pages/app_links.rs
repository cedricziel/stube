//! The app-link association files (design.md §6) that let Android and iOS
//! deliver the claimed `stube-app` redirect only to the signed Stube apps.
//! Built once from `[identity.app_links]`; a platform with no app answers
//! 404 `not-found`.

use axum::Router;
use axum::body::Bytes;
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use serde_json::json;
use stube_sdk::problem::{CoreProblem, Problem};

use crate::config::AppLinksConfig;
use crate::oauth::clients::APP_CALLBACK_PATH;
use crate::oauth::metadata::public_json;

/// `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association`
/// for `links` (404 for every platform when `None`).
pub(crate) fn router(links: Option<&AppLinksConfig>) -> Router {
    let android = links.filter(|l| !l.android.is_empty()).map(|l| {
        json!(
            l.android
                .iter()
                .map(|app| json!({
                    "relation": ["delegate_permission/common.handle_all_urls"],
                    "target": {
                        "namespace": "android_app",
                        "package_name": app.package,
                        "sha256_cert_fingerprints": app.sha256_fingerprints,
                    },
                }))
                .collect::<Vec<_>>()
        )
    });
    let ios = links.filter(|l| !l.ios.is_empty()).map(|l| {
        // `appIDs`/`components` for iOS 13+, `appID`/`paths` and `apps` for
        // older releases.
        json!({
            "applinks": {
                "apps": [],
                "details": l.ios.iter().map(|app| json!({
                    "appID": app.app_id(),
                    "appIDs": [app.app_id()],
                    "paths": [APP_CALLBACK_PATH],
                    "components": [{ "/": APP_CALLBACK_PATH }],
                })).collect::<Vec<_>>(),
            },
        })
    });
    Router::new()
        .route(
            "/.well-known/assetlinks.json",
            association(android.map(|doc| doc.to_string().into())),
        )
        .route(
            "/.well-known/apple-app-site-association",
            association(ios.map(|doc| doc.to_string().into())),
        )
}

/// Serves `doc` (rendered once; the OSes accept only `application/json`)
/// or 404 `not-found`.
fn association(doc: Option<Bytes>) -> MethodRouter {
    get(move || {
        let doc = doc.clone();
        async move { serve(doc) }
    })
}

fn serve(doc: Option<Bytes>) -> Response {
    match doc {
        Some(doc) => public_json(doc, "application/json"),
        None => Problem::core(CoreProblem::NotFound).into_response(),
    }
}
