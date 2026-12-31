//! `/device-setup`: the page behind a link that sets up a device. The link's token is in
//! its fragment, which no browser sends, so the page is the same for everyone and opening
//! it changes nothing. Its script asks what the token is for, and the person's tap
//! redeems it. The page needs no session.

use std::net::IpAddr;

use askama::Template;
use axum::extract::{FromRequest, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use serde::Deserialize;
use serde_json::json;
use url::{Position, Url};
use zeroize::Zeroizing;

use super::texts::{self, Texts};
use super::{
    Pages, asset, json_error, json_rate_limited, message_in, page_not_found, rate_limited, render,
};
use crate::authn::login::LoginError;
use crate::device_setup::{DeviceSetupError, DeviceSetups, Redeemed, apple, names};

const SCRIPT: &str = include_str!("../../static/device-setup.js");

#[derive(Template)]
#[template(path = "device_setup.html")]
struct SetupPage {
    t: &'static Texts,
}

#[derive(Template)]
#[template(path = "device_setup_android.html")]
struct AndroidPage {
    t: &'static Texts,
    /// One for each account in `DAVx5`, which finds one calendar address in each.
    accounts: Vec<AndroidAccount>,
    apps: String,
}

struct AndroidAccount {
    apps: String,
    link: Zeroizing<String>,
    /// It holds one app at its own address.
    own: bool,
}

impl AndroidAccount {
    /// The accounts for `setup`: one for all apps that `DAVx5` finds from the server's
    /// address, then one for each of the others.
    fn all(public_url: &Url, setup: &Redeemed, t: &Texts) -> Vec<Self> {
        let (found, own): (Vec<_>, Vec<_>) = setup.account.apps.iter().partition(|app| app.found);
        let mut accounts = Vec::new();
        if !found.is_empty() {
            accounts.push(Self {
                apps: names(found, t.lang, t.device_setup.and),
                link: davx5(public_url, setup, "/"),
                own: false,
            });
        }
        accounts.extend(own.into_iter().map(|app| Self {
            apps: app.called(t.lang).to_owned(),
            link: davx5(public_url, setup, &format!("/dav/{}/", app.id)),
            own: true,
        }));
        accounts
    }
}

/// `GET /device-setup`.
pub(super) async fn page() -> Response {
    render(
        &SetupPage {
            t: texts::current(),
        },
        StatusCode::OK,
    )
}

pub(super) async fn script() -> Response {
    asset("text/javascript; charset=utf-8", SCRIPT)
}

#[derive(Deserialize)]
struct TokenForm {
    token: Zeroizing<String>,
    /// What takes the accounts: the Apple setup file when absent.
    to: Option<Target>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Target {
    DavX5,
}

/// Why a request ends early.
enum Refused {
    NotFound,
    Dead,
    Limited(crate::authn::throttle::RateLimited),
    Unavailable,
}

impl Refused {
    fn unavailable(error: &dyn std::fmt::Display) -> Self {
        tracing::error!(%error, "a device could not be set up");
        Self::Unavailable
    }

    async fn page(self) -> Response {
        match self {
            Self::NotFound => page_not_found().await,
            Self::Dead => {
                let t = texts::current();
                message_in(t, StatusCode::NOT_FOUND, t.device_setup.dead_page)
            }
            Self::Limited(limited) => rate_limited(&limited),
            Self::Unavailable => {
                let t = texts::current();
                let failed = t.device_setup.failed_page;
                message_in(t, StatusCode::SERVICE_UNAVAILABLE, failed)
            }
        }
    }

    fn json(self) -> Response {
        let t = &texts::current().device_setup;
        match self {
            Self::NotFound | Self::Dead => json_error(StatusCode::NOT_FOUND, t.dead_answer),
            Self::Limited(limited) => json_rate_limited(&limited),
            Self::Unavailable => json_error(StatusCode::SERVICE_UNAVAILABLE, t.failed_answer),
        }
    }
}

/// The answer of `ask` for the request's token. Only a link that does not work counts
/// against the client's address, so nobody who shares the address can block a living one.
async fn answer<T>(
    pages: &Pages,
    request: Request,
    ask: impl AsyncFnOnce(DeviceSetups, TokenForm) -> Result<T, DeviceSetupError>,
) -> Result<T, Refused> {
    let setups = pages.0.device_setups.clone().ok_or(Refused::NotFound)?;
    let ip: IpAddr = pages.request_ip(&request).ok_or(Refused::Unavailable)?;
    let result = match Form::<TokenForm>::from_request(request, &()).await {
        Ok(Form(form)) => ask(setups, form).await,
        Err(_) => Err(DeviceSetupError::Dead),
    };
    match result {
        Err(DeviceSetupError::Dead | DeviceSetupError::Repeated) => {
            Err(match pages.0.login.device_setup_failure(ip).await {
                Ok(()) => Refused::Dead,
                Err(LoginError::RateLimited(limited)) => Refused::Limited(limited),
                Err(error) => Refused::unavailable(&error),
            })
        }
        result => result.map_err(|error| Refused::unavailable(&error)),
    }
}

/// `POST /device-setup/details`: what the link is for. It keeps working.
pub(super) async fn details(State(pages): State<Pages>, request: Request) -> Response {
    let found = answer(&pages, request, async |setups, form| {
        setups.details(&form.token).await
    });
    let lang = texts::current().lang;
    match found.await {
        Ok(account) => Json(json!({
            "server": pages.0.origin,
            "household": account.household_name,
            "username": account.username,
            "device": account.device,
            "apps": account.apps.iter().map(|app| app.called(lang)).collect::<Vec<_>>(),
            // Those that Android shows only in a further app.
            "own": account.apps.iter().filter(|app| !app.found).map(|app| app.called(lang)).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(refused) => refused.json(),
    }
}

/// `POST /device-setup`: uses up the link and answers with the Apple setup file, or with a
/// page that opens `DAVx5`.
pub(super) async fn redeem(State(pages): State<Pages>, request: Request) -> Response {
    let redeemed = answer(&pages, request, async |setups, form| {
        Ok((setups.redeem(&form.token).await?, form.to))
    });
    match redeemed.await {
        Ok((setup, Some(Target::DavX5))) => {
            let t = texts::current();
            let mut answer = render(
                &AndroidPage {
                    t,
                    accounts: AndroidAccount::all(&pages.0.config.public_url, &setup, t),
                    apps: names(&setup.account.apps, t.lang, t.device_setup.and),
                },
                StatusCode::OK,
            );
            answer
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            answer
        }
        Ok((setup, None)) => (
            [
                (header::CONTENT_TYPE, "application/x-apple-aspen-config"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"stube.mobileconfig\"",
                ),
                (header::CACHE_CONTROL, "no-store"),
            ],
            apple::profile(&pages.0.config.public_url, &setup).to_string(),
        )
            .into_response(),
        Err(refused) => refused.page().await,
    }
}

/// The link that opens `DAVx5`, and no other app, with `setup` at `path` filled in. Android turns it
/// into `davx5://…` for the named package. That app reads `davx5` as `https` and splits the
/// user information at each colon. Neither value can hold a character that a URL escapes.
/// It has no `browser_fallback_url`, so a browser without the app gets no address to load.
fn davx5(public_url: &Url, setup: &Redeemed, path: &str) -> Zeroizing<String> {
    let host = &public_url[Position::BeforeHost..Position::AfterPort];
    Zeroizing::new(format!(
        "intent://{}:{}@{host}{path}#Intent;scheme=davx5;package=at.bitfire.davdroid;end",
        setup.account.username, *setup.password.value
    ))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::HeaderMap;

    use super::*;
    use crate::accounts::Language;

    /// `web/system` tests the page's script against these files, so they hold the page as
    /// served. `UPDATE_FIXTURES=1` writes them anew.
    #[tokio::test]
    async fn the_checked_in_pages_are_the_served_ones() {
        for (language, name) in [(Language::English, "en"), (Language::German, "de")] {
            let response = texts::answer_in(language, &HeaderMap::new(), page()).await;
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let served = String::from_utf8(body.to_vec()).unwrap() + "\n";
            let file = format!(
                "{}/testdata/device-setup.{name}.html",
                env!("CARGO_MANIFEST_DIR")
            );
            if std::env::var_os("UPDATE_FIXTURES").is_some() {
                std::fs::write(&file, &served).unwrap();
            }
            assert_eq!(
                std::fs::read_to_string(&file).unwrap_or_default(),
                served,
                "{file} is stale: run `UPDATE_FIXTURES=1 cargo test -p stube-identity {}`",
                "the_checked_in_pages_are_the_served_ones"
            );
        }
    }
}
