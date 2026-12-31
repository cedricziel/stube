//! Downloads a share link's guest starts with a form post (client-architecture D27):
//! the link's access token arrives in the body, the answer is an attachment the browser
//! saves, and every refusal is a page that says why. A post from another site gets an empty
//! `204` and learns nothing.

mod page;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use http::request::Parts;
use http::{HeaderValue, StatusCode};
use stube_sdk::{AuthMethods, Principal, PrincipalKind};

use crate::auth::{self, VERIFY_TIMEOUT, Verifiers, challenge};
use crate::ratelimit::Unauthenticated;
use crate::table::RouteEntry;
use crate::web_session::fetch_site;

pub(crate) use page::OwnPage;

/// The one field of the form.
const FIELD: &str = "access_token";

/// The largest form read, whatever the route allows.
const FORM_LIMIT: usize = 8 * 1024;

/// Marks an answer no other origin may read, whatever `[server.cors]` allows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoCors;

/// Puts the answer rules of [`AuthMethods::LinkForm`] routes around `routes`; the route
/// lookup layer must wrap the result.
pub(crate) fn with_link_form(routes: Router) -> Router {
    routes.layer(middleware::from_fn(answer))
}

async fn answer(request: Request, next: Next) -> Response {
    let form = request
        .extensions()
        .get::<Arc<RouteEntry>>()
        .is_some_and(|entry| entry.meta.auth == AuthMethods::LinkForm);
    if !form {
        return next.run(request).await;
    }
    if fetch_site(request.headers()).is_some_and(|site| site != "same-origin") {
        return no_cors((StatusCode::NO_CONTENT, [(CACHE_CONTROL, "no-store")]).into_response());
    }
    let asked = request.headers().clone();
    let route = auth::template(&request);
    let mut response = next.run(request).await;
    if response.status() != StatusCode::OK {
        tracing::debug!(?route, status = %response.status(), "form download refused");
        return no_cors(page::page(response, &asked).await);
    }
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let disposition = headers.get(CONTENT_DISPOSITION).map(attachment);
    headers.insert(
        CONTENT_DISPOSITION,
        disposition.unwrap_or_else(|| HeaderValue::from_static("attachment")),
    );
    no_cors(response)
}

/// `disposition` as an attachment, its file name kept.
fn attachment(disposition: &HeaderValue) -> HeaderValue {
    let value = disposition.to_str().unwrap_or_default();
    let parameters = value.find(';').map_or("", |at| &value[at..]);
    HeaderValue::from_str(&format!("attachment{parameters}"))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

fn no_cors(mut response: Response) -> Response {
    response.extensions_mut().insert(NoCors);
    response
}

/// The link principal of the form in `body`, checked and counted as its token would be
/// in an `Authorization` header. The outer layer answers whatever refuses it with a page.
pub(crate) async fn principal(
    verifiers: &Verifiers,
    parts: &Parts,
    body: Body,
    unauthenticated: &Unauthenticated,
    route: Option<&str>,
) -> Result<Option<Principal>, Response> {
    let Some(token) = token(parts, body).await else {
        unauthenticated.take()?;
        return Err(challenge(false, Some("invalid_request")));
    };
    let mut bearing = parts.clone();
    bearing.headers.insert(AUTHORIZATION, token);
    match auth::principal(
        verifiers,
        &bearing,
        AuthMethods::Bearer,
        unauthenticated,
        route,
    )
    .await?
    {
        Some(principal) if principal.kind() == PrincipalKind::Link => Ok(Some(principal)),
        _ => Err(challenge(false, Some("invalid_token"))),
    }
}

/// The `Authorization` value of a form that holds the token and nothing else, on a
/// request without that header.
async fn token(parts: &Parts, body: Body) -> Option<HeaderValue> {
    let form = parts
        .headers
        .get(CONTENT_TYPE)?
        .to_str()
        .ok()?
        .split(';')
        .next()?
        .trim()
        .eq_ignore_ascii_case("application/x-www-form-urlencoded");
    if !form || parts.headers.contains_key(AUTHORIZATION) {
        return None;
    }
    let read = axum::body::to_bytes(body, FORM_LIMIT);
    let bytes = tokio::time::timeout(VERIFY_TIMEOUT, read)
        .await
        .ok()?
        .ok()?;
    let mut fields = form_urlencoded::parse(&bytes);
    let (name, value) = fields.next()?;
    if name != FIELD || value.is_empty() || fields.next().is_some() {
        return None;
    }
    let mut header = HeaderValue::from_str(&format!("Bearer {value}")).ok()?;
    header.set_sensitive(true);
    Some(header)
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse as _;
    use axum::routing::post;
    use http::{HeaderMap, Method, StatusCode};
    use std::sync::{Arc, Mutex};
    use stube_sdk::blobs::BlobError;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{
        CoreProblem, GlobalId, HouseholdId, Jti, Principal, Problem, RouteMeta, RouteSpec,
    };

    use crate::RouteTable;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx, send_body, user,
    };

    const LINK: &str = "link-token-s3cr3t";
    const FORM: &str = "application/x-www-form-urlencoded";
    /// What a handler tells in its problem and no guest may read.
    const REASON: &str = "node 42 of the house";

    fn link() -> Principal {
        let id: GlobalId = "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
            .parse()
            .unwrap();
        Principal::mint_link(
            id,
            HouseholdId::new(),
            Jti::new("link-1"),
            ["files:read"].into_iter().collect(),
        )
    }

    fn module() -> TestModule {
        TestModule::new("files", |c| {
            c.add(
                RouteSpec::new(
                    1,
                    Method::POST,
                    "/get/{what}",
                    post(
                        |axum::extract::Path(what): axum::extract::Path<String>,
                         principal: Principal| async move {
                            let refused =
                                |problem: Problem| problem.with_detail(REASON).into_response();
                            match what.as_str() {
                                "gone" => return refused(Problem::core(CoreProblem::NotFound)),
                                "forbidden" => {
                                    return refused(Problem::core(CoreProblem::Forbidden));
                                }
                                "away" => {
                                    let away = "disk 7".to_owned();
                                    return Problem::from(BlobError::Unavailable(away))
                                        .into_response();
                                }
                                "busy" => {
                                    return (StatusCode::SERVICE_UNAVAILABLE, REASON)
                                        .into_response();
                                }
                                "broken" => {
                                    return Problem::internal(&std::io::Error::other(REASON))
                                        .into_response();
                                }
                                _ => {}
                            }
                            let disposition = match what.as_str() {
                                "inline" => "inline; filename=\"a.png\"",
                                _ => "attachment; filename=\"a.bin\"",
                            };
                            (
                                [
                                    ("content-type", "image/png"),
                                    ("content-disposition", disposition),
                                    ("cache-control", "private, no-cache"),
                                ],
                                format!("bytes of {}", principal.token_id().as_str()),
                            )
                                .into_response()
                        },
                    ),
                    Operation::new(),
                )
                .with_meta(RouteMeta::link_download()),
            )
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/notes",
                post(|_: Principal| async { "written" }),
                Operation::new(),
            ));
        })
    }

    fn app() -> axum::Router {
        app_with(&crate::testing::rate_limits())
    }

    fn app_with(limits: &crate::RateLimits) -> axum::Router {
        let scopes = ["files:read", "files:write"];
        let verifiers = crate::Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept(LINK, link())
                    .accept("account", user("account", &scopes))
                    .reject("ended"),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        RouteTable::build(&contributions(vec![module()]).unwrap())
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &crate::testing::binding(),
                limits,
                &crate::testing::idempotency(),
            )
    }

    async fn submit(
        what: &str,
        headers: &[(&str, &str)],
        body: impl Into<String>,
    ) -> (StatusCode, HeaderMap, String) {
        let path = format!("/api/files/v1/get/{what}");
        send_body(app(), "POST", &path, headers, body.into()).await
    }

    fn token(value: &str) -> String {
        format!("access_token={value}")
    }

    /// The page a refused form is answered with says `title` and carries nothing else.
    fn assert_page(
        (status, headers, body): (StatusCode, HeaderMap, String),
        expected: StatusCode,
        title: &str,
        why: &str,
    ) {
        assert_eq!(status, expected, "{why}: {body}");
        assert!(body.contains(&format!("<h1>{title}</h1>")), "{why}: {body}");
        assert_eq!(headers["content-type"], "text/html; charset=utf-8", "{why}");
        assert_eq!(headers["cache-control"], "no-store", "{why}");
        assert_eq!(headers["vary"], "accept-language", "{why}");
        assert_eq!(headers["referrer-policy"], "no-referrer", "{why}");
        assert_eq!(headers["x-content-type-options"], "nosniff", "{why}");
        // It must open, not be saved in place of the file.
        assert!(!headers.contains_key("content-disposition"), "{why}");
        assert!(!headers.contains_key("www-authenticate"), "{why}");
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.starts_with("default-src 'none'"), "{why}: {policy}");
        assert!(!body.contains(LINK), "{why}");
        assert!(!body.contains(REASON), "{why}: {body}");
    }

    fn assert_dead_link(answer: (StatusCode, HeaderMap, String), why: &str) {
        assert_page(
            answer,
            StatusCode::FORBIDDEN,
            "This link does not work",
            why,
        );
    }

    #[tokio::test]
    async fn a_links_token_in_the_body_downloads_an_attachment() {
        for site in [&[][..], &[("sec-fetch-site", "same-origin")][..]] {
            let headers = [&[("content-type", FORM)][..], site].concat();
            let (status, headers, body) = submit("file", &headers, token(LINK)).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "bytes of link-1"));
            assert_eq!(
                headers["content-disposition"],
                "attachment; filename=\"a.bin\""
            );
            assert_eq!(headers["cache-control"], "no-store");
            assert_eq!(headers["x-content-type-options"], "nosniff");
            assert!(
                headers["content-security-policy"]
                    .to_str()
                    .unwrap()
                    .contains("sandbox")
            );
        }
    }

    #[tokio::test]
    async fn nothing_is_shown_in_the_browser() {
        let (_, headers, _) = submit("inline", &[("content-type", FORM)], token(LINK)).await;
        assert_eq!(
            headers["content-disposition"],
            "attachment; filename=\"a.png\""
        );
    }

    #[tokio::test]
    async fn whatever_is_wrong_with_the_token_reads_the_same() {
        let form = [("content-type", FORM)];
        for (why, body) in [
            ("an account's token", token("account")),
            ("an ended link", token("ended")),
            ("an unknown token", token("nothing")),
            ("no token", String::new()),
            ("another field", format!("{}&extra=1", token(LINK))),
            ("two tokens", format!("{}&{}", token(LINK), token(LINK))),
            ("a token that is no header", token("a%0Ab")),
        ] {
            assert_dead_link(submit("file", &form, body).await, why);
        }
        let other = [("content-type", "text/plain")];
        assert_dead_link(submit("file", &other, token(LINK)).await, "not a form");
    }

    #[tokio::test]
    async fn a_form_over_the_limit_saves_nothing() {
        let form = [("content-type", FORM)];
        assert_page(
            submit("file", &form, token(&"x".repeat(9000))).await,
            StatusCode::PAYLOAD_TOO_LARGE,
            "This could not be saved",
            "a body over the limit",
        );
    }

    #[tokio::test]
    async fn a_failed_save_says_why() {
        let gone = "This is not here any more";
        for (what, status, title) in [
            ("gone", StatusCode::NOT_FOUND, gone),
            // A guest does not learn that there is something they may not have.
            ("forbidden", StatusCode::NOT_FOUND, gone),
            (
                "away",
                StatusCode::SERVICE_UNAVAILABLE,
                "Storage is not available right now",
            ),
            // Unavailable for another reason than the storage.
            (
                "busy",
                StatusCode::SERVICE_UNAVAILABLE,
                "This could not be saved",
            ),
            (
                "broken",
                StatusCode::INTERNAL_SERVER_ERROR,
                "This could not be saved",
            ),
        ] {
            let answer = submit(what, &[("content-type", FORM)], token(LINK)).await;
            assert!(!answer.2.contains("disk 7"), "{}", answer.2);
            assert_page(answer, status, title, what);
        }
    }

    #[tokio::test]
    async fn the_page_speaks_the_language_of_the_browser() {
        for (asked, lang, title) in [
            ("de-AT,de;q=0.9,en;q=0.8", "de", "Das ist nicht mehr da"),
            ("fr, DE;q=0.7", "de", "Das ist nicht mehr da"),
            ("en-GB,de;q=0.5", "en", "This is not here any more"),
            ("fr", "en", "This is not here any more"),
        ] {
            let headers = [("content-type", FORM), ("accept-language", asked)];
            let answer = submit("gone", &headers, token(LINK)).await;
            assert!(
                answer.2.contains(&format!("<html lang=\"{lang}\">")),
                "{asked}: {}",
                answer.2
            );
            assert_page(answer, StatusCode::NOT_FOUND, title, asked);
        }
    }

    #[tokio::test]
    async fn only_the_body_counts() {
        let bearer = format!("Bearer {LINK}");
        for body in [String::new(), token(LINK)] {
            let headers = [("content-type", FORM), ("authorization", bearer.as_str())];
            assert_dead_link(
                submit("file", &headers, body).await,
                "an Authorization header",
            );
        }
    }

    #[tokio::test]
    async fn another_site_is_refused() {
        for site in ["cross-site", "same-site", "none"] {
            let headers = [("content-type", FORM), ("sec-fetch-site", site)];
            let (status, headers, body) = submit("file", &headers, token(LINK)).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NO_CONTENT, ""),
                "{site}"
            );
            assert_eq!(headers["cache-control"], "no-store", "{site}");
        }
    }

    #[tokio::test]
    async fn other_routes_take_no_token_from_a_body() {
        let form = [("content-type", FORM)];
        let (status, _, _) =
            send_body(app(), "POST", "/api/files/v1/notes", &form, token(LINK)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn no_origin_may_read_the_answer() {
        let origin = "https://app.example";
        let cors = crate::CorsConfig {
            allowed_origins: vec![origin.to_owned()],
        };
        let headers = [("content-type", FORM), ("origin", origin)];
        for body in [token(LINK), token("ended")] {
            let app = crate::with_cors(app(), &cors);
            let path = "/api/files/v1/get/file";
            let (_, sent, _) = send_body(app, "POST", path, &headers, body).await;
            assert!(!sent.contains_key("access-control-allow-origin"));
        }
    }

    #[tokio::test]
    async fn a_rate_limited_form_says_to_wait() {
        let one = std::num::NonZeroU32::MIN;
        let config = crate::RateLimitConfig {
            ip: crate::Quota::new(one, one),
            ..Default::default()
        };
        let limits = crate::testing::limits_with(config);
        let app = app_with(&limits);
        let path = "/api/files/v1/get/file";
        let form = [("content-type", FORM)];
        let (first, _, _) = send_body(app.clone(), "POST", path, &form, token(LINK)).await;
        assert_eq!(first, StatusCode::OK);
        assert_page(
            send_body(app, "POST", path, &form, token(LINK)).await,
            StatusCode::TOO_MANY_REQUESTS,
            "Too many requests just now",
            "over the limit",
        );
    }

    #[test]
    fn only_a_post_route_takes_a_form() {
        let get = TestModule::new("files", |c| {
            c.add(
                RouteSpec::new(
                    1,
                    Method::GET,
                    "/get",
                    axum::routing::get(|| async {}),
                    Operation::new(),
                )
                .with_meta(RouteMeta::link_download()),
            );
        });
        let errors = contributions(vec![get]).map(|all| RouteTable::build(&all).map(|_| ()));
        assert!(!matches!(errors, Ok(Ok(()))));
    }

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn the_token_reaches_no_log_or_answer() {
        let log = Log::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::FULL)
            .with_writer(move || writer.clone())
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        tracing::info!("capturing");
        let form = [("content-type", FORM)];
        for (what, body) in [
            ("file", token(LINK)),
            ("gone", token(LINK)),
            ("file", format!("{}&extra=1", token(LINK))),
            ("file", format!("token={LINK}")),
        ] {
            let (_, headers, answer) = submit(what, &form, body).await;
            assert!(!answer.contains(LINK) && !format!("{headers:?}").contains(LINK));
        }
        let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(log.contains("capturing"));
        assert!(!log.contains(LINK), "{log}");
    }
}
