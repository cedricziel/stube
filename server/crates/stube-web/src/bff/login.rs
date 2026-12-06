//! `GET /bff/login` (design D16, login): starts a sign-in at identity's
//! authorization endpoint as `stube-web`.

use std::sync::Arc;

use axum::extract::{RawQuery, State};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::header::{LOCATION, SET_COOKIE};
use http::{HeaderMap, HeaderValue, StatusCode};
use sha2::{Digest, Sha256};
use stube_identity::crypto::fill_random;
use stube_identity::oauth::clients::{WEB_CALLBACK_PATH, WEB_CLIENT_ID};

use super::flow::{self, Flow, Mode, Purpose};
use super::return_to::validate_return_to;
use super::{BffServices, cookie, cookies, failure_page, page_headers, set_cookie, store};

/// The scopes of a household sign-in besides the modules'.
const HOUSEHOLD_SCOPES: &str =
    "openid profile email offline_access core:read core:write core:admin";
/// The scopes of an administrator sign-in.
const ADMIN_SCOPES: &str = "openid instance:admin";

/// The first value of query parameter `name`.
fn param<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// 32 random bytes, base64url.
fn random_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    fill_random(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

/// The scopes `purpose` requests on an instance with `modules` enabled.
fn scopes(purpose: Purpose, modules: &[String]) -> String {
    if purpose == Purpose::Admin {
        return ADMIN_SCOPES.to_owned();
    }
    let mut scopes = HOUSEHOLD_SCOPES.to_owned();
    for module in modules {
        for access in ["read", "write"] {
            scopes.extend([" ", module, ":", access]);
        }
    }
    scopes
}

pub(super) async fn login(
    State(bff): State<Arc<BffServices>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let pairs: Vec<(String, String)> =
        url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let (Some(purpose), Some(mode)) = (
        Purpose::parse(param(&pairs, "purpose")),
        Mode::parse(param(&pairs, "mode")),
    ) else {
        return failure_page(StatusCode::BAD_REQUEST, HeaderMap::new(), None);
    };
    let return_to = validate_return_to(param(&pairs, "return_to").unwrap_or("/")).to_owned();
    let started = stube_identity::clock::Clock::now(&*bff.clock);
    let now = started.unix_timestamp();
    let (Some(state), Some(verifier), Some(nonce)) =
        (random_token(), random_token(), random_token())
    else {
        tracing::error!("no random bytes for a sign-in");
        return failure_page(StatusCode::SERVICE_UNAVAILABLE, HeaderMap::new(), None);
    };
    let flow = Flow {
        state,
        verifier,
        nonce,
        purpose,
        mode,
        return_to,
        // The login request is same-origin, so it carries the session
        // cookie; the callback may not.
        session: (purpose != Purpose::Household)
            .then(|| cookie(&headers, store::COOKIE).map(store::cookie_hash))
            .flatten(),
        exp: now + flow::LIFETIME_SECS,
        created_ms: i64::try_from(started.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX),
    };
    let Some(sealed) = flow.seal(&*bff.sealer) else {
        tracing::error!("could not seal a sign-in flow");
        return failure_page(StatusCode::SERVICE_UNAVAILABLE, HeaderMap::new(), None);
    };

    let mut response_headers = HeaderMap::new();
    page_headers(&mut response_headers);
    // At most `MAX_FLOWS` flows: the oldest (and any that do not open) go.
    for name in flows_to_clear(&bff, &headers) {
        if let Some(clear) = set_cookie(&name, "", 0, "Lax") {
            response_headers.append(SET_COOKIE, clear);
        }
    }
    if let Some(cookie) = set_cookie(&flow.cookie_name(), &sealed, flow::LIFETIME_SECS, "Lax") {
        response_headers.append(SET_COOKIE, cookie);
    }
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(flow.verifier.as_bytes()));
    let origin = bff.origin();
    let mut authorize = url::form_urlencoded::Serializer::new(String::new());
    authorize
        .append_pair("response_type", "code")
        .append_pair("client_id", WEB_CLIENT_ID)
        .append_pair("redirect_uri", &format!("{origin}{WEB_CALLBACK_PATH}"))
        .append_pair("scope", &scopes(purpose, &bff.modules))
        .append_pair("state", &flow.state)
        .append_pair("nonce", &flow.nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &format!("{origin}/api"));
    if matches!(purpose, Purpose::StepUp | Purpose::Admin) {
        authorize.append_pair("max_age", "0");
    }
    let location = format!("/oauth/authorize?{}", authorize.finish());
    match HeaderValue::from_str(&location) {
        Ok(location) => {
            response_headers.insert(LOCATION, location);
            (StatusCode::SEE_OTHER, response_headers).into_response()
        }
        Err(_) => failure_page(StatusCode::INTERNAL_SERVER_ERROR, HeaderMap::new(), None),
    }
}

/// The flow cookies to clear so that, with the new one, at most
/// [`flow::MAX_FLOWS`] remain: every cookie that does not open, then the
/// oldest.
fn flows_to_clear(bff: &BffServices, headers: &HeaderMap) -> Vec<String> {
    let mut open = Vec::new();
    let mut clear = Vec::new();
    for (name, value) in cookies(headers).filter(|(n, _)| n.starts_with(flow::PREFIX)) {
        match Flow::open(&*bff.sealer, name, value) {
            Some(flow) => open.push((flow.created_ms, name.to_owned())),
            None => clear.push(name.to_owned()),
        }
    }
    open.sort();
    let excess = (open.len() + 1).saturating_sub(flow::MAX_FLOWS);
    clear.extend(open.into_iter().take(excess).map(|(_, name)| name));
    clear
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;
    use crate::bff::testing::{NOW, services, services_with_clock};

    struct Answer {
        status: StatusCode,
        headers: HeaderMap,
    }

    impl Answer {
        fn authorize_param(&self, name: &str) -> Option<String> {
            let location = self.headers.get(LOCATION)?.to_str().ok()?;
            let query = location.strip_prefix("/oauth/authorize?")?;
            url::form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        }

        fn set_cookies(&self) -> Vec<&str> {
            self.headers
                .get_all(SET_COOKIE)
                .iter()
                .map(|v| v.to_str().unwrap())
                .collect()
        }

        /// The new flow cookie as `(name, value, attributes)`.
        fn flow_cookie(&self) -> (String, String, String) {
            let cookie = self
                .set_cookies()
                .into_iter()
                .find(|c| !c.contains("Max-Age=0"))
                .unwrap()
                .to_owned();
            let (pair, attributes) = cookie.split_once("; ").unwrap();
            let (name, value) = pair.split_once('=').unwrap();
            (name.into(), value.into(), attributes.into())
        }
    }

    async fn get(bff: &BffServices, path: &str, cookie: Option<&str>) -> Answer {
        let mut request = http::Request::get(path);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let response = crate::bff::router(bff.clone())
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let _ = body.collect().await.unwrap();
        Answer {
            status: parts.status,
            headers: parts.headers,
        }
    }

    #[tokio::test]
    async fn flow_cookie_is_sealed_host_prefixed_lax() {
        let bff = services();
        let answer = get(&bff, "/bff/login?return_to=%2Fapp%2Ffiles&mode=popup", None).await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER);
        assert_eq!(answer.headers["cache-control"], "no-store");
        let (name, value, attributes) = answer.flow_cookie();
        let state = answer.authorize_param("state").unwrap();
        assert_eq!(name, format!("__Host-stube_web_flow_{}", &state[..8]));
        assert_eq!(
            attributes,
            "Path=/; Max-Age=600; HttpOnly; Secure; SameSite=Lax"
        );
        // Sealed: nothing of the flow reads in the clear.
        let nonce = answer.authorize_param("nonce").unwrap();
        assert!(!value.contains(&state) && !value.contains(&nonce));
        let flow = Flow::open(&*bff.sealer, &name, &value).unwrap();
        assert_eq!(flow.state, state);
        assert_eq!(flow.nonce, nonce);
        assert_eq!(flow.purpose, Purpose::Household);
        assert_eq!(flow.mode, Mode::Popup);
        assert_eq!(flow.return_to, "/app/files");
        assert_eq!(flow.exp, NOW + 600);
        assert_eq!(flow.created_ms, NOW * 1000);
        // Debug output names no secret.
        let debug = format!("{flow:?}");
        assert!(
            !debug.contains(&flow.verifier) && !debug.contains(&nonce),
            "{debug}"
        );
        // Bound to its name, so it cannot be replayed under another.
        assert!(Flow::open(&*bff.sealer, "__Host-stube_web_flow_xxxxxxxx", &value).is_none());

        // PKCE S256 over the sealed verifier, and the household scopes.
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(flow.verifier.as_bytes()));
        assert_eq!(answer.authorize_param("code_challenge").unwrap(), challenge);
        assert_eq!(
            answer.authorize_param("code_challenge_method").as_deref(),
            Some("S256")
        );
        assert_eq!(
            answer.authorize_param("client_id").as_deref(),
            Some("stube-web")
        );
        assert_eq!(
            answer.authorize_param("redirect_uri").as_deref(),
            Some("https://home.example/bff/callback")
        );
        assert_eq!(
            answer.authorize_param("resource").as_deref(),
            Some("https://home.example/api")
        );
        assert_eq!(
            answer.authorize_param("scope").as_deref(),
            Some(
                "openid profile email offline_access core:read core:write core:admin \
                 files:read files:write music:read music:write"
            )
        );
        assert_eq!(answer.authorize_param("max_age"), None);
    }

    #[tokio::test]
    async fn fourth_flow_drops_oldest() {
        let (bff, clock) = services_with_clock();
        let mut jar: Vec<(String, String)> = Vec::new();
        for _ in 0..3 {
            let cookie_header = jar
                .iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            let answer = get(
                &bff,
                "/bff/login",
                Some(cookie_header.as_str()).filter(|c| !c.is_empty()),
            )
            .await;
            assert!(
                answer
                    .set_cookies()
                    .iter()
                    .all(|c| !c.contains("Max-Age=0"))
            );
            let (name, value, _) = answer.flow_cookie();
            jar.push((name, value));
            // Later flows started later, if only by a millisecond.
            clock.advance(time::Duration::milliseconds(1));
        }
        let header = jar
            .iter()
            .map(|(n, v)| format!("{n}={v}"))
            .chain(["__Host-stube_web_flow_garbage0=junk".to_owned()])
            .collect::<Vec<_>>()
            .join("; ");
        let answer = get(&bff, "/bff/login", Some(&header)).await;
        let cleared: Vec<&str> = answer
            .set_cookies()
            .into_iter()
            .filter(|c| c.contains("Max-Age=0"))
            .collect();
        assert_eq!(cleared.len(), 2, "{cleared:?}");
        assert!(
            cleared
                .iter()
                .any(|c| c.starts_with(&format!("{}=;", jar[0].0)))
        );
        assert!(
            cleared
                .iter()
                .any(|c| c.starts_with("__Host-stube_web_flow_garbage0=;"))
        );
        assert!(
            cleared
                .iter()
                .all(|c| c.ends_with("HttpOnly; Secure; SameSite=Lax"))
        );
    }

    #[tokio::test]
    async fn admin_purpose_requests_instance_admin_with_max_age_0() {
        let bff = services();
        let answer = get(&bff, "/bff/login?purpose=admin", None).await;
        assert_eq!(
            answer.authorize_param("scope").as_deref(),
            Some("openid instance:admin")
        );
        assert_eq!(answer.authorize_param("max_age").as_deref(), Some("0"));
        let answer = get(&bff, "/bff/login?purpose=step_up", None).await;
        assert!(
            answer
                .authorize_param("scope")
                .unwrap()
                .contains("core:read")
        );
        assert_eq!(answer.authorize_param("max_age").as_deref(), Some("0"));
        let answer = get(&bff, "/bff/login?purpose=scope", None).await;
        assert_eq!(answer.authorize_param("max_age"), None);
    }

    #[tokio::test]
    async fn unknown_purpose_or_mode_is_refused() {
        let bff = services();
        for query in [
            "purpose=step-up",
            "purpose=",
            "mode=window",
            "mode=popup&purpose=x",
        ] {
            let answer = get(&bff, &format!("/bff/login?{query}"), None).await;
            assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{query}");
            assert!(answer.headers.get(LOCATION).is_none(), "{query}");
            assert!(answer.set_cookies().is_empty(), "{query}");
        }
    }

    #[tokio::test]
    async fn refused_return_target_becomes_root() {
        let bff = services();
        let answer = get(
            &bff,
            "/bff/login?return_to=https%3A%2F%2Fevil.example%2F",
            None,
        )
        .await;
        let (name, value, _) = answer.flow_cookie();
        let flow = Flow::open(&*bff.sealer, &name, &value).unwrap();
        assert_eq!(flow.return_to, "/");
    }
}
