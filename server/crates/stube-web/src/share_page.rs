//! `GET /ui/link-entry/{id}` (design D27): what the share page needs to mount a module for
//! a guest. No authentication: it names a module's code, never anyone's data.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, StatusCode};

use crate::Bundles;
use crate::manifest::bundle_info;
use crate::serve::{NO_CACHE, base_headers};

/// `bundles` are those of the modules enabled on this instance; `build` is the shell's
/// build id, as the manifest carries it.
pub(crate) fn router(bundles: Bundles, build: &str) -> Router {
    Router::new()
        .route("/ui/link-entry/{id}", get(entry))
        .with_state(Arc::new((bundles, build.to_owned())))
}

async fn entry(State(state): State<Arc<(Bundles, String)>>, Path(id): Path<String>) -> Response {
    let (bundles, build) = &*state;
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    let Some(bundle) = bundles.get(&id) else {
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, NO_CACHE);
    let body = serde_json::json!({ "build": build, "bundle": bundle_info(&id, bundle) });
    (StatusCode::OK, headers, body.to_string()).into_response()
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use stube_sdk::web::{Runtime, WebBundle, WebBundleMeta, WebFile};
    use tower::ServiceExt as _;

    use super::*;

    const FILES: &[WebFile] = &[WebFile::new("index-AbC12345.js", b"export {}")];

    fn files() -> WebBundle {
        let runtime = Runtime::Shared { svelte: "5.60.2" };
        let meta = WebBundleMeta::new("^1", runtime, "index-AbC12345.js");
        WebBundle::new("files", meta, FILES)
    }

    async fn get(bundles: Vec<WebBundle>, id: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let request = http::Request::get(format!("/ui/link-entry/{id}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let app = router(bundles.into_iter().collect(), "sha256:build");
        let response = app.oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = body.collect().await.unwrap().to_bytes().to_vec();
        (parts.status, parts.headers, body)
    }

    #[tokio::test]
    async fn link_entry_matches_manifest_bundle() {
        let (status, headers, body) = get(vec![files()], "files").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        assert_eq!(headers[CACHE_CONTROL], "no-cache");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "build": "sha256:build",
                "bundle": bundle_info("files", &files()),
            })
        );
    }

    /// A module disabled on the instance contributes no bundle.
    #[tokio::test]
    async fn link_entry_for_disabled_module_is_404() {
        let unbuilt = WebBundle::new("photos", WebBundleMeta::unbuilt(), &[]);
        for id in ["music", "photos", "nothing"] {
            let (status, _, body) = get(vec![files(), unbuilt], id).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{id}");
            assert!(body.is_empty(), "{id}");
        }
    }
}
