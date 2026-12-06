//! `GET /ui/modules/{id}/{*file}` (design D2): the files of each enabled module's web
//! bundle, without authentication since they are code, not data.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_sdk::contributions::AllContributions;
use stube_sdk::web::WebBundle;

use crate::serve::{IMMUTABLE, NO_CACHE, base_headers, content_hashed, content_type};

/// The built web bundles of the modules enabled on this instance, by module id.
///
/// A module disabled on the instance contributes nothing, so its files are unknown here.
#[derive(Debug, Clone, Default)]
pub struct Bundles {
    by_module: BTreeMap<&'static str, WebBundle>,
}

impl Bundles {
    /// The built bundles among validated contributions `all`.
    #[must_use]
    pub fn from_contributions(all: &AllContributions) -> Self {
        Self::from_iter(all.get::<WebBundle>().map(|(_, bundle)| *bundle))
    }

    /// The bundle of module `id`, if it was built.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&WebBundle> {
        self.by_module.get(id)
    }
}

impl FromIterator<WebBundle> for Bundles {
    /// Keeps the built bundles, keyed by their module.
    fn from_iter<I: IntoIterator<Item = WebBundle>>(bundles: I) -> Self {
        Self {
            by_module: bundles
                .into_iter()
                .filter(|bundle| bundle.meta.built)
                .map(|bundle| (bundle.module, bundle))
                .collect(),
        }
    }
}

pub(crate) fn router(bundles: Bundles) -> Router {
    Router::new()
        .route("/ui/modules/{id}/{*file}", get(file))
        .with_state(Arc::new(bundles))
}

async fn file(
    State(bundles): State<Arc<Bundles>>,
    Path((id, file)): Path<(String, String)>,
) -> Response {
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    // The validator admitted only allow-listed extensions; checked again for the header.
    let found = bundles
        .get(&id)
        .and_then(|bundle| bundle.file(&file))
        .and_then(|found| Some((content_type(found.path)?, found.bytes)));
    let Some((kind, bytes)) = found else {
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    let cache = if content_hashed(&file) {
        IMMUTABLE
    } else {
        NO_CACHE
    };
    headers.insert(CACHE_CONTROL, cache);
    (StatusCode::OK, headers, bytes).into_response()
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use stube_sdk::web::{Runtime, WebBundleMeta, WebFile};
    use tower::ServiceExt as _;

    use super::*;

    const FILES: &[WebFile] = &[
        WebFile::new("index-AbC12345.js", b"export function mount() {}"),
        WebFile::new("chunks/view-Zz9_8yX1.js", b"export {}"),
        WebFile::new("index-AbC12345.css", b":host{}"),
        WebFile::new("icon.svg", b"<svg/>"),
    ];

    fn app() -> Router {
        let files = WebBundle::new(
            "files",
            WebBundleMeta::new(
                "^1",
                Runtime::Shared { svelte: "5.60.2" },
                "index-AbC12345.js",
            ),
            FILES,
        );
        let unbuilt = WebBundle::new("stube-notes/web/dist", WebBundleMeta::unbuilt(), &[]);
        router([files, unbuilt].into_iter().collect())
    }

    async fn get(path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let request = http::Request::get(path)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = body.collect().await.unwrap().to_bytes().to_vec();
        (parts.status, parts.headers, body)
    }

    fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
        headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    #[tokio::test]
    async fn entry_is_text_javascript_immutable() {
        for (path, kind, body) in [
            (
                "/ui/modules/files/index-AbC12345.js",
                "text/javascript",
                FILES[0].bytes,
            ),
            (
                "/ui/modules/files/chunks/view-Zz9_8yX1.js",
                "text/javascript",
                FILES[1].bytes,
            ),
            (
                "/ui/modules/files/index-AbC12345.css",
                "text/css",
                FILES[2].bytes,
            ),
        ] {
            let (status, headers, bytes) = get(path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(bytes, body, "{path}");
            assert_eq!(header(&headers, "content-type"), kind, "{path}");
            assert_eq!(
                header(&headers, "cache-control"),
                "public, max-age=31536000, immutable",
                "{path}"
            );
            assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
            assert_eq!(
                header(&headers, "cross-origin-resource-policy"),
                "same-origin"
            );
        }
        // A name without a content hash may change in place.
        let (status, headers, _) = get("/ui/modules/files/icon.svg").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(header(&headers, "content-type"), "image/svg+xml");
        assert_eq!(header(&headers, "cache-control"), "no-cache");
    }

    #[tokio::test]
    async fn unknown_file_is_404() {
        for path in [
            "/ui/modules/files/missing.js",
            "/ui/modules/files/../files/index-AbC12345.js",
            "/ui/modules/files/%2e%2e/index-AbC12345.js",
            "/ui/modules/photos/index-AbC12345.js",
            // An unbuilt bundle has no files, whatever its key.
            "/ui/modules/stube-notes/web/dist/index.js",
        ] {
            let (status, headers, body) = get(path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(body.is_empty(), "{path}");
            assert_eq!(
                header(&headers, "x-content-type-options"),
                "nosniff",
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn instance_disabled_module_is_404() {
        struct Files;
        impl stube_sdk::Module for Files {
            fn manifest(&self) -> stube_sdk::Manifest {
                stube_sdk::Manifest::new("files", "1.0.0").contract("^1")
            }
            fn contribute(
                &self,
                c: &mut stube_sdk::Contributions,
            ) -> Result<(), stube_sdk::ModuleError> {
                c.add(WebBundle::new(
                    "files",
                    WebBundleMeta::new("^1", Runtime::Bundled, "index-AbC12345.js"),
                    FILES,
                ));
                Ok(())
            }
        }
        let mut registry = stube_sdk::Registry::default();
        registry.register(Box::new(Files)).unwrap();
        let mut validators = stube_sdk::Validators::new();
        crate::WebBundleValidator::register(&mut validators).unwrap();
        for (config, expected) in [
            (stube_sdk::ModulesConfig::default(), StatusCode::OK),
            (
                stube_sdk::ModulesConfig::default().disable("files"),
                StatusCode::NOT_FOUND,
            ),
        ] {
            let order = registry.resolve(&config).unwrap();
            let all = stube_sdk::contributions::collect(&order, &validators)
                .unwrap()
                .contributions;
            let request = http::Request::get("/ui/modules/files/index-AbC12345.js")
                .body(axum::body::Body::empty())
                .unwrap();
            let response = router(Bundles::from_contributions(&all))
                .oneshot(request)
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
        }
    }
}
