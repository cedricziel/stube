//! Every route of identity's pages is reachable through `PAGE_PATHS`, which
//! the server binary mounts them at: a page missing there answers the
//! gateway's 404 on a live instance although identity's own router serves it.

use axum::Router;
use axum::body::Body;
use axum::routing::any;
use http::{Request, StatusCode};
use tower::ServiceExt as _;

/// The pages router's source; every `.route("…")` in it is a page.
const PAGES_SOURCE: &str = include_str!("../src/pages/mod.rs");

/// The paths of every `.route(` call in `source`, with each `{param}` or
/// `{*rest}` filled in with a sample segment.
fn page_routes(source: &str) -> Vec<String> {
    source
        .split(".route(")
        .skip(1)
        .filter_map(|after| {
            let after = after.trim_start().strip_prefix('"')?;
            let path = &after[..after.find('"')?];
            Some(
                path.split('/')
                    .map(|segment| {
                        if segment.starts_with('{') {
                            "x"
                        } else {
                            segment
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_page_route_is_mounted_by_page_paths() {
    let routes = page_routes(PAGES_SOURCE);
    // The parser found the router, including the invitation page.
    assert!(routes.len() > 10, "{routes:?}");
    assert!(routes.iter().any(|r| r == "/invite/x"), "{routes:?}");

    // As `stube`'s `page_routes` does: each path forwards to the pages, and
    // anything else falls through to the rest of the server.
    let mut mounted = Router::new();
    for path in stube_identity::PAGE_PATHS {
        mounted = mounted.route(path, any(|| async { StatusCode::OK }));
    }
    let mounted = mounted.fallback(|| async { StatusCode::IM_A_TEAPOT });

    let mut missing = Vec::new();
    for route in &routes {
        let request = Request::get(route).body(Body::empty()).unwrap();
        let status = mounted.clone().oneshot(request).await.unwrap().status();
        if status != StatusCode::OK {
            missing.push(route.clone());
        }
    }
    assert!(missing.is_empty(), "not in PAGE_PATHS: {missing:?}");
}
