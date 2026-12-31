//! The page a guest gets in place of a file that could not be saved (client-architecture
//! D27). It says why in fixed words: no name, no ID, nothing from the problem it replaces.

use axum::response::{IntoResponse, Response};
use http::header::{
    ACCEPT_LANGUAGE, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, VARY,
    X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderMap, StatusCode};
use serde::Deserialize;
use stube_sdk::blobs::STORAGE_UNAVAILABLE;

/// Marks a page of Stube's own among the answers of the route table, which would
/// otherwise turn it into a problem document or a download.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OwnPage;

/// More than any problem document that names its type first.
const PROBLEM_LIMIT: usize = 64 * 1024;

const CSP: &str = "default-src 'none'; style-src 'self'; font-src 'self'; img-src data:; \
                   form-action 'none'; frame-ancestors 'none'; base-uri 'none'";

/// Why nothing was saved, as far as a guest may know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// The token opens nothing: the link ended, or it never was a link's.
    Link,
    /// Not there, or not for this link; the page does not say which.
    Gone,
    Busy,
    Storage,
    Other,
}

/// The page for `refused`, in the language `asked` prefers.
pub(super) async fn page(refused: Response, asked: &HeaderMap) -> Response {
    let status = refused.status();
    let (status, reason) = match status {
        // A `401` would have to name a way to sign in, and a guest has none.
        StatusCode::UNAUTHORIZED => (StatusCode::FORBIDDEN, Reason::Link),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => (StatusCode::NOT_FOUND, Reason::Gone),
        StatusCode::TOO_MANY_REQUESTS => (status, Reason::Busy),
        StatusCode::SERVICE_UNAVAILABLE if storage_is_away(refused).await => {
            (status, Reason::Storage)
        }
        _ if status.is_client_error() || status.is_server_error() => (status, Reason::Other),
        _ => (StatusCode::BAD_REQUEST, Reason::Other),
    };
    let german = prefers_german(asked);
    let lang = if german { "de" } else { "en" };
    let (title, detail) = words(reason, german);
    let html = format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · Stube</title>
<link rel="stylesheet" href="/static/stube.css">
</head>
<body>
<main class="card">
<p class="brand"><span class="mark" aria-hidden="true"></span> Stube</p>
<h1>{title}</h1>
<p class="intro">{detail}</p>
</main>
</body>
</html>
"#
    );
    let headers = [
        (CONTENT_TYPE, "text/html; charset=utf-8"),
        (CACHE_CONTROL, "no-store"),
        (VARY, "accept-language"),
        (REFERRER_POLICY, "no-referrer"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (CONTENT_SECURITY_POLICY, CSP),
    ];
    let mut response = (status, headers, html).into_response();
    response.extensions_mut().insert(OwnPage);
    response
}

/// Whether `refused` is the problem of a storage that is away, not another `503`.
async fn storage_is_away(refused: Response) -> bool {
    #[derive(Deserialize)]
    struct Named {
        r#type: String,
    }
    let Ok(body) = axum::body::to_bytes(refused.into_body(), PROBLEM_LIMIT).await else {
        return false;
    };
    serde_json::from_slice::<Named>(&body).is_ok_and(|named| named.r#type == STORAGE_UNAVAILABLE)
}

/// Whether German comes before English in `asked`. Browsers send the languages in the
/// order their owner wants them, so the weights are not read.
fn prefers_german(asked: &HeaderMap) -> bool {
    asked
        .get_all(ACCEPT_LANGUAGE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|range| range.trim().split(['-', ';']).next())
        .find(|tag| tag.eq_ignore_ascii_case("de") || tag.eq_ignore_ascii_case("en"))
        .is_some_and(|tag| tag.eq_ignore_ascii_case("de"))
}

/// The title and the explanation. The link's page forgets its link when it is left, so each
/// text says how to open it again.
fn words(reason: Reason, german: bool) -> (&'static str, &'static str) {
    match (reason, german) {
        (Reason::Link, false) => (
            "This link does not work",
            "Open it again from the message you got. If it still does not work, ask the person \
             who sent it for a new one.",
        ),
        (Reason::Link, true) => (
            "Dieser Link funktioniert nicht",
            "Öffne ihn noch einmal aus der Nachricht, die du bekommen hast. Wenn er dann immer \
             noch nicht funktioniert, bitte die Person, die ihn geschickt hat, um einen neuen.",
        ),
        (Reason::Gone, false) => (
            "This is not here any more",
            "Nothing was saved. Open the link again from the message you got to see what is \
             there now.",
        ),
        (Reason::Gone, true) => (
            "Das ist nicht mehr da",
            "Es wurde nichts gespeichert. Öffne den Link noch einmal aus der Nachricht, die du \
             bekommen hast, um zu sehen, was jetzt da ist.",
        ),
        (Reason::Busy, false) => (
            "Too many requests just now",
            "Nothing was saved. Wait a minute, then open the link again from the message you \
             got.",
        ),
        (Reason::Busy, true) => (
            "Gerade zu viele Anfragen",
            "Es wurde nichts gespeichert. Warte eine Minute und öffne den Link dann noch einmal \
             aus der Nachricht, die du bekommen hast.",
        ),
        (Reason::Storage, false) => (
            "Storage is not available right now",
            "Nothing was saved. Try again later: open the link again from the message you got.",
        ),
        (Reason::Storage, true) => (
            "Der Speicher ist gerade nicht verfügbar",
            "Es wurde nichts gespeichert. Versuche es später noch einmal: Öffne den Link aus \
             der Nachricht, die du bekommen hast.",
        ),
        (Reason::Other, false) => (
            "This could not be saved",
            "Open the link again from the message you got, then try once more.",
        ),
        (Reason::Other, true) => (
            "Das konnte nicht gespeichert werden",
            "Öffne den Link noch einmal aus der Nachricht, die du bekommen hast, und versuche \
             es dann erneut.",
        ),
    }
}
