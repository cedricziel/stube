//! The app-link association files (design.md §6) that let Android and iOS
//! deliver the claimed `stube-app` redirect only to the signed Stube apps.
//! Built once from `[identity.app_links]`; each iOS app is listed only for its
//! own callback path (the General app also for `/app/*` when `deep_links` is
//! on), and a platform with no app answers 404 `not-found`.

use axum::Router;
use axum::body::Bytes;
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use serde_json::{Value, json};
use stube_sdk::problem::{CoreProblem, Problem};

use crate::config::{AppLinksConfig, IosApp};
use crate::oauth::clients::APP_GENERAL_CALLBACK_PATH;
use crate::oauth::metadata::public_json;

/// The web desktop's deep-link prefix (`<public_url>/app/<module>/<route>`).
const APP_PATHS: &str = "/app/*";

/// `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association`
/// for `links` (404 for every platform when `None`).
pub(crate) fn router(links: Option<&AppLinksConfig>) -> Router {
    let android = links.and_then(assetlinks).map(|doc| doc.to_string().into());
    let ios = links.and_then(aasa).map(|doc| doc.to_string().into());
    Router::new()
        .route("/.well-known/assetlinks.json", association(android))
        .route("/.well-known/apple-app-site-association", association(ios))
}

/// Every Android app with the hosts it handles; Android binds the callback
/// path through each app's own intent filter, so the file carries no paths.
fn assetlinks(links: &AppLinksConfig) -> Option<Value> {
    let apps: Vec<Value> = links
        .apps
        .iter()
        .filter_map(|app| app.android.as_ref())
        .map(|android| {
            json!({
                "relation": ["delegate_permission/common.handle_all_urls"],
                "target": {
                    "namespace": "android_app",
                    "package_name": android.package,
                    "sha256_cert_fingerprints": android.sha256_fingerprints,
                },
            })
        })
        .collect();
    (!apps.is_empty()).then_some(Value::Array(apps))
}

/// One entry per iOS app, naming only that app for its own callback path.
///
/// With `deep_links` on, the General app's entry also lists [`APP_PATHS`];
/// no other app's entry changes.
///
/// The iOS 13+ format only: Apple advises against mixing it with the legacy
/// `appID`/`paths` keys (TN3155), and the apps need iOS 13.
fn aasa(links: &AppLinksConfig) -> Option<Value> {
    let details: Vec<Value> = links
        .apps
        .iter()
        .filter_map(|app| {
            app.ios.as_ref().map(|ios| {
                let mut components = vec![json!({"/": app.callback_path})];
                if links.deep_links && app.callback_path == APP_GENERAL_CALLBACK_PATH {
                    components.push(json!({"/": APP_PATHS}));
                }
                json!({
                    "appIDs": [ios.app_id()],
                    "components": components,
                })
            })
        })
        .collect();
    if details.is_empty() {
        return None;
    }
    // `applinks` delivers the callback path; `webcredentials` is what
    // `ASWebAuthenticationSession` requires to hand an `https` callback back
    // to the app (mobile-apps design D2).
    let app_ids: Vec<String> = links
        .apps
        .iter()
        .filter_map(|app| app.ios.as_ref().map(IosApp::app_id))
        .collect();
    Some(json!({
        "applinks": {"details": details},
        "webcredentials": {"apps": app_ids},
    }))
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
