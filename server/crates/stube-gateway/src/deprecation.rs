//! Deprecation headers (design §12): every response of a deprecated route carries
//! `Deprecation: @<unix>` (RFC 9745), `Sunset: <HTTP-date>` (RFC 8594) when a removal
//! date is set, and `Link` headers with the relations `deprecation` and `sunset` for
//! the documentation URLs that exist. Errors carry them too, the pipeline's rejections
//! included, so a client learns of the deprecation whatever it gets back.

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::header::LINK;
use http::{HeaderMap, HeaderName, HeaderValue};
use stube_sdk::Deprecation;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

use crate::table::RouteEntry;

const DEPRECATION: HeaderName = HeaderName::from_static("deprecation");
const SUNSET: HeaderName = HeaderName::from_static("sunset");

/// Puts the deprecation headers on every response of `routes`; the route lookup layer
/// must wrap the result.
pub(crate) fn with_deprecation(routes: Router) -> Router {
    routes.layer(middleware::from_fn(announce))
}

async fn announce(request: Request, next: Next) -> Response {
    let deprecation = request
        .extensions()
        .get::<Arc<RouteEntry>>()
        .and_then(|entry| entry.meta.deprecation.clone());
    let mut response = next.run(request).await;
    if let Some(deprecation) = deprecation {
        add_headers(response.headers_mut(), &deprecation);
    }
    response
}

/// An IMF-fixdate (RFC 9110 §5.6.7).
fn http_date(at: OffsetDateTime) -> Option<String> {
    at.to_offset(UtcOffset::UTC)
        .format(format_description!(
            "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
        ))
        .ok()
}

fn add_headers(headers: &mut HeaderMap, deprecation: &Deprecation) {
    let mut values = vec![(
        DEPRECATION,
        format!("@{}", deprecation.since().unix_timestamp()),
    )];
    if let Some(sunset) = deprecation.sunset().and_then(http_date) {
        values.push((SUNSET, sunset));
    }
    for (url, relation) in [
        (deprecation.link(), "deprecation"),
        (deprecation.sunset_link(), "sunset"),
    ] {
        if let Some(url) = url {
            values.push((LINK, format!("<{url}>; rel=\"{relation}\"")));
        }
    }
    for (name, value) in values {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.append(name, value);
        } else {
            // A module's documentation URL with control characters: drop that header,
            // keep the others.
            tracing::error!(%name, "deprecation header is no header text");
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::{get, post};
    use http::header::WWW_AUTHENTICATE;
    use http::{Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{RouteMeta, RouteSpec};
    use time::macros::datetime;

    use super::*;
    use crate::RouteTable;
    use crate::testing::{AUTH, TestModule, contributions, ctx, send};

    fn deprecation() -> Deprecation {
        Deprecation::new(
            datetime!(2027-01-01 0:00 UTC),
            Some(datetime!(2027-07-01 0:00 UTC)),
        )
        .unwrap()
        .with_link("https://stube.example/docs/v1")
        .with_sunset_link("https://stube.example/docs/v2")
    }

    fn app() -> Router {
        let files = TestModule::new("files", |c| {
            c.add(
                RouteSpec::new(
                    1,
                    Method::GET,
                    "/old",
                    get(|| async { "old" }),
                    Operation::new(),
                )
                .with_meta(RouteMeta::rest(&Method::GET).deprecated(deprecation())),
            )
            .add(
                RouteSpec::new(
                    1,
                    Method::POST,
                    "/old",
                    post(|| async { "posted" }),
                    Operation::new(),
                )
                .with_meta(
                    RouteMeta::rest(&Method::POST)
                        .with_extra_scope("core:admin")
                        .deprecated(deprecation()),
                ),
            )
            .add(RouteSpec::new(
                1,
                Method::GET,
                "/new",
                get(|| async { "new" }),
                Operation::new(),
            ));
        });
        crate::with_error_rendering(
            RouteTable::build(&contributions(vec![files]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &crate::testing::verifiers(),
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &crate::testing::idempotency(),
                ),
        )
    }

    #[tokio::test]
    async fn deprecated_route_sends_deprecation_and_sunset() {
        let (status, headers, body) = send(app(), "GET", "/api/files/v1/old", &[AUTH]).await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "old"));
        assert_eq!(headers[DEPRECATION], "@1798761600");
        assert_eq!(headers[SUNSET], "Thu, 01 Jul 2027 00:00:00 GMT");
        let links: Vec<_> = headers.get_all(LINK).iter().collect();
        assert_eq!(
            links,
            [
                "<https://stube.example/docs/v1>; rel=\"deprecation\"",
                "<https://stube.example/docs/v2>; rel=\"sunset\""
            ]
        );

        let (_, current, _) = send(app(), "GET", "/api/files/v1/new", &[AUTH]).await;
        assert!(!current.contains_key(DEPRECATION), "{current:?}");
    }

    #[tokio::test]
    async fn deprecated_route_error_keeps_deprecation_header() {
        let (status, headers, body) = send(app(), "POST", "/api/files/v1/old", &[AUTH]).await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("urn:stube:problem:forbidden"), "{body}");
        assert!(headers.contains_key(WWW_AUTHENTICATE));
        assert_eq!(headers[DEPRECATION], "@1798761600");
        assert_eq!(headers[SUNSET], "Thu, 01 Jul 2027 00:00:00 GMT");
    }

    #[test]
    fn deprecation_link_that_breaks_the_link_header_fails_startup() {
        let files = TestModule::new("files", |c| {
            c.add(
                RouteSpec::new(
                    1,
                    Method::GET,
                    "/old",
                    get(|| async { "old" }),
                    Operation::new(),
                )
                .with_meta(
                    RouteMeta::rest(&Method::GET)
                        .deprecated(deprecation().with_link("https://x/doc>; rel=\"next")),
                ),
            );
        });
        let errors = contributions(vec![files]).unwrap_err();
        assert!(errors[0].reason.contains("deprecation links"), "{errors:?}");
    }
}
