//! `/device-setup`: the page behind a link that sets up a device. The link's token is in
//! its fragment, which no browser sends, so the page is the same for everyone and opening
//! it changes nothing. Its script asks what the token is for, and the person's tap
//! redeems it. The page needs no session.

use std::net::IpAddr;

use askama::Template;
use axum::extract::{FromRequest, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use serde::Deserialize;
use serde_json::json;
use zeroize::Zeroizing;

use super::{
    Pages, asset, json_error, json_rate_limited, message, page_not_found, rate_limited, render,
};
use crate::authn::login::LoginError;
use crate::authn::throttle::Reservation;
use crate::device_setup::{DeviceSetupError, DeviceSetups, apple};

const SCRIPT: &str = include_str!("../../static/device-setup.js");

#[derive(Template)]
#[template(path = "device_setup.html")]
struct SetupPage;

/// `GET /device-setup`.
pub(super) async fn page() -> Response {
    render(&SetupPage, StatusCode::OK)
}

pub(super) async fn script() -> Response {
    asset("text/javascript; charset=utf-8", SCRIPT)
}

#[derive(Deserialize)]
struct TokenForm {
    token: Zeroizing<String>,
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
            Self::Dead => message(
                StatusCode::NOT_FOUND,
                "This link does not work",
                "A link sets up one device and works for 10 minutes. Open Stube and choose \
                 Set up this device to make a new one.",
            ),
            Self::Limited(limited) => rate_limited(&limited),
            Self::Unavailable => message(
                StatusCode::SERVICE_UNAVAILABLE,
                "The device could not be set up",
                "Stube could not finish this right now. Go back to Stube and make a new link in \
                 a moment.",
            ),
        }
    }

    fn json(self) -> Response {
        match self {
            Self::NotFound | Self::Dead => {
                json_error(StatusCode::NOT_FOUND, "This link does not work.")
            }
            Self::Limited(limited) => json_rate_limited(&limited),
            Self::Unavailable => json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Stube could not check this link right now.",
            ),
        }
    }
}

/// The links, the request's token and a counted attempt from its client IP, which a
/// living token gets back.
async fn attempt(
    pages: &Pages,
    request: Request,
) -> Result<(DeviceSetups, Zeroizing<String>, Reservation), Refused> {
    let setups = pages.0.device_setups.clone().ok_or(Refused::NotFound)?;
    let ip: IpAddr = pages.request_ip(&request).ok_or(Refused::Unavailable)?;
    let reservation = match pages.0.login.device_setup_attempt(ip).await {
        Ok(reservation) => reservation,
        Err(LoginError::RateLimited(limited)) => return Err(Refused::Limited(limited)),
        Err(error) => return Err(Refused::unavailable(&error)),
    };
    let Ok(Form(form)) = Form::<TokenForm>::from_request(request, &()).await else {
        return Err(Refused::Dead);
    };
    Ok((setups, form.token, reservation))
}

/// Settles the attempt: only a link that does not work counts.
async fn settled<T>(
    pages: &Pages,
    reservation: Reservation,
    result: Result<T, DeviceSetupError>,
) -> Result<T, Refused> {
    match result {
        Err(DeviceSetupError::Dead | DeviceSetupError::Repeated) => Err(Refused::Dead),
        result => {
            pages.0.login.release(reservation).await;
            result.map_err(|error| Refused::unavailable(&error))
        }
    }
}

/// `POST /device-setup/details`: what the link is for. It keeps working.
pub(super) async fn details(State(pages): State<Pages>, request: Request) -> Response {
    let found = async {
        let (setups, token, reservation) = attempt(&pages, request).await?;
        settled(&pages, reservation, setups.details(&token).await).await
    };
    match found.await {
        Ok(account) => Json(json!({
            "server": pages.0.origin,
            "household": account.household_name,
            "username": account.username,
            "device": account.device,
            "apps": account.apps.iter().map(|app| &app.name).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(refused) => refused.json(),
    }
}

/// `POST /device-setup`: uses up the link and answers with the Apple setup file.
pub(super) async fn redeem(State(pages): State<Pages>, request: Request) -> Response {
    let redeemed = async {
        let (setups, token, reservation) = attempt(&pages, request).await?;
        settled(&pages, reservation, setups.redeem(&token).await).await
    };
    match redeemed.await {
        Ok(setup) => (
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
