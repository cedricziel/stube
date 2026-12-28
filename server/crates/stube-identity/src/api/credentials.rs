//! `/me/sessions`, `/me/passkeys`, `/me/federated-identities`, `/me/password` and
//! `/me/recovery-codes`:
//! the caller's sign-ins and credentials (the `authentication` spec). Every
//! change of a credential needs step-up.

use axum::body::Bytes;
use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{AccountId, CoreProblem, HouseholdId, Principal, Problem};
use time::OffsetDateTime;
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;
use zeroize::Zeroizing;

use super::{ApiHandle, Route, account_of, internal, json};
use crate::authn::passkey::{CeremonyId, PasskeyError, PasskeyId};
use crate::authn::password::PasswordError;
use crate::authn::recovery::{RecoveryError, display};
use crate::authn::session::{ABSOLUTE_TIMEOUT, IDLE_TIMEOUT};
use crate::authn::totp::TotpSecret;
use crate::federation::links::LinkError;
use crate::oauth::token::revoke_children;

pub(super) fn routes() -> Vec<Route> {
    vec![
        (Method::GET, "/me/sessions", "listMySessions", get(sessions)),
        (
            Method::DELETE,
            "/me/sessions/{id}",
            "endMySession",
            delete(end_session),
        ),
        (Method::GET, "/me/passkeys", "listMyPasskeys", get(passkeys)),
        (
            Method::POST,
            "/me/passkeys/registration",
            "startPasskeyRegistration",
            post(start_registration),
        ),
        (
            Method::POST,
            "/me/passkeys/registration/finish",
            "finishPasskeyRegistration",
            post(finish_registration),
        ),
        (
            Method::DELETE,
            "/me/passkeys/{id}",
            "deleteMyPasskey",
            delete(delete_passkey),
        ),
        (
            Method::GET,
            "/me/federated-identities",
            "listMyFederatedIdentities",
            get(federated_identities),
        ),
        (
            Method::DELETE,
            "/me/federated-identities/{id}",
            "unlinkMyFederatedIdentity",
            delete(unlink),
        ),
        (Method::PUT, "/me/password", "setMyPassword", put(password)),
        (
            Method::GET,
            "/me/recovery-codes",
            "getRecoveryCodeStatus",
            get(recovery_status),
        ),
        (
            Method::POST,
            "/me/recovery-codes",
            "generateRecoveryCodes",
            post(recovery_codes),
        ),
    ]
}

/// A path id that is not a UUID names nothing.
fn uuid_path(id: &str) -> Result<Uuid, Problem> {
    Uuid::parse_str(id).map_err(|_| Problem::core(CoreProblem::NotFound))
}

fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

async fn sessions(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    let now = services.clock.now();
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let browsers: Vec<BrowserRow> = sqlx::query_as(
        "SELECT id, user_agent, created_at, last_seen_at, host(ip) FROM core.sessions \
         WHERE account_id = $1 AND last_seen_at > $2 AND created_at > $3 \
         ORDER BY created_at, id",
    )
    .bind(account)
    .bind(now - IDLE_TIMEOUT)
    .bind(now - ABSOLUTE_TIMEOUT)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    let grants: Vec<GrantRow> = sqlx::query_as(
        "SELECT f.id, f.client_id, c.name, f.household_id, h.name, f.created_at, \
           (SELECT max(t.issued_at) FROM core.refresh_tokens t WHERE t.family_id = f.id) \
         FROM core.refresh_families f \
         JOIN core.oauth_clients c ON c.id = f.client_id \
         LEFT JOIN core.households h ON h.id = f.household_id \
         WHERE f.account_id = $1 AND f.revoked_at IS NULL AND f.absolute_expires_at > $2 \
           AND h.deleted_at IS NULL \
           AND EXISTS (SELECT 1 FROM core.refresh_tokens t WHERE t.family_id = f.id \
                       AND t.rotated_at IS NULL AND t.idle_expires_at > $2) \
         ORDER BY f.created_at, f.id",
    )
    .bind(account)
    .bind(now)
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    // The token's `sid` names its refresh family or browser session: that
    // entry is this device.
    let current = principal.session_id().map(|sid| sid.uuid());
    let items: Vec<Value> = browsers
        .into_iter()
        .map(|(id, user_agent, created_at, last_used_at, ip)| {
            json!({
                "id": id,
                "type": "browser",
                "client": user_agent.unwrap_or_else(|| "Browser".into()),
                "client_id": null,
                "household": null,
                "household_id": null,
                "created_at": rfc3339(created_at),
                "last_used_at": rfc3339(last_used_at),
                "ip": ip,
                "current": current == Some(id),
            })
        })
        .chain(grants.into_iter().map(
            |(id, client_id, client, household_id, household, created_at, last_used_at)| {
                json!({
                    "id": id,
                    "type": "grant",
                    "client": client,
                    "client_id": client_id,
                    "household": household,
                    "household_id": household_id,
                    "created_at": rfc3339(created_at),
                    "last_used_at": last_used_at.map(rfc3339),
                    "ip": null,
                    "current": current == Some(id),
                })
            },
        ))
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

/// A browser session: id, user agent, created, last seen, IP.
type BrowserRow = (
    Uuid,
    Option<String>,
    OffsetDateTime,
    OffsetDateTime,
    Option<String>,
);

/// A refresh-token grant: family id, client id and name, household id and
/// name, created, last used.
type GrantRow = (
    Uuid,
    String,
    String,
    Option<HouseholdId>,
    Option<String>,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Ends the caller's browser session or refresh-token grant `id`; a grant's
/// family is revoked and its `sid` recorded, so its access tokens stop too.
async fn end_session(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.first_party(&principal).await?;
    let id = uuid_path(&id)?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let now = services.clock.now();
    // A browser session can be a token's `sid` too.
    let browser: Option<OffsetDateTime> = sqlx::query_scalar(
        "DELETE FROM core.sessions WHERE id = $1 AND account_id = $2 RETURNING created_at",
    )
    .bind(id)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(internal)?;
    let expires = if let Some(created_at) = browser {
        created_at + ABSOLUTE_TIMEOUT
    } else {
        let expires = sqlx::query_scalar(
            "UPDATE core.refresh_families SET revoked_at = $3 \
             WHERE id = $1 AND account_id = $2 AND revoked_at IS NULL \
             RETURNING absolute_expires_at",
        )
        .bind(id)
        .bind(account)
        .bind(now)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?
        .ok_or_else(not_found)?;
        revoke_children(&mut tx, id, now).await.map_err(internal)?;
        expires
    };
    sqlx::query(
        "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) VALUES ($1, $2, $3) \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(id)
    .bind(now)
    .bind(expires)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

fn passkey_problem(error: PasskeyError) -> Problem {
    match error {
        PasskeyError::NotFound => not_found(),
        PasskeyError::LastCredential | PasskeyError::AlreadyRegistered => {
            Problem::core(CoreProblem::Conflict).with_detail(error.to_string())
        }
        PasskeyError::InvalidName => {
            Problem::validation([FieldError::new("/name", error.to_string())])
        }
        PasskeyError::CeremonyInvalid => {
            Problem::validation([FieldError::new("/ceremony", error.to_string())])
        }
        PasskeyError::Config(_) => Problem::core(CoreProblem::Conflict)
            .with_detail("passkeys need server.public_url with a domain name"),
        PasskeyError::RegistrationFailed(_) => {
            Problem::validation([FieldError::new("/credential", error.to_string())])
        }
        error => internal(error),
    }
}

async fn passkeys(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let listed = handle
        .get()?
        .passkeys
        .list(account_of(&principal)?)
        .await
        .map_err(passkey_problem)?;
    let items: Vec<Value> = listed
        .into_iter()
        .map(|passkey| {
            json!({
                "id": passkey.id.uuid(),
                "name": passkey.name,
                "possibly_cloned": passkey.possibly_cloned,
                "created_at": rfc3339(passkey.created_at),
                "last_used_at": passkey.last_used_at.map(rfc3339),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

async fn start_registration(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    let (ceremony, options) = services
        .passkeys
        .start_registration(account)
        .await
        .map_err(passkey_problem)?;
    Ok(Json(
        json!({ "ceremony": ceremony.uuid(), "options": options }),
    ))
}

#[derive(Deserialize)]
struct FinishRegistration {
    ceremony: Uuid,
    name: String,
    credential: RegisterPublicKeyCredential,
}

async fn finish_registration(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    let finish: FinishRegistration = json(&body)?;
    let id = services
        .passkeys
        .finish_registration(
            account,
            CeremonyId::from_uuid(finish.ceremony),
            &finish.name,
            &finish.credential,
        )
        .await
        .map_err(passkey_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id.uuid(), "name": finish.name.trim() })),
    )
        .into_response())
}

async fn delete_passkey(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    services
        .passkeys
        .delete(account, PasskeyId::from_uuid(uuid_path(&id)?))
        .await
        .map_err(passkey_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

fn link_problem(error: LinkError) -> Problem {
    match error {
        LinkError::NotFound => not_found(),
        LinkError::OnlySignIn | LinkError::LinkedElsewhere => {
            Problem::core(CoreProblem::Conflict).with_detail(error.to_string())
        }
        LinkError::Db(error) => internal(error),
    }
}

async fn federated_identities(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let linked = handle
        .get()?
        .federation()?
        .linked(account_of(&principal)?)
        .await
        .map_err(link_problem)?;
    let items: Vec<Value> = linked
        .into_iter()
        .map(|identity| {
            json!({
                "id": identity.id,
                "provider_name": identity.provider_name,
                "iss": identity.iss,
                "sub": identity.sub,
                "email": identity.email,
                "linked_at": rfc3339(identity.linked_at),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

async fn unlink(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    services
        .federation()?
        .unlink(account, uuid_path(&id)?)
        .await
        .map_err(link_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SetPassword {
    password: Zeroizing<String>,
    totp_secret: Zeroizing<String>,
    totp_code: String,
}

async fn password(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    let set: SetPassword = json(&body)?;
    let secret = TotpSecret::from_base32(&set.totp_secret).ok_or_else(|| {
        Problem::validation([FieldError::new(
            "/totp_secret",
            "a TOTP secret is 160 bits in base32",
        )])
    })?;
    services
        .passwords
        .set(account, &set.password, &secret, &set.totp_code)
        .await
        .map_err(|error| match error {
            PasswordError::TooShort | PasswordError::TooLong => {
                Problem::validation([FieldError::new("/password", error.to_string())])
            }
            PasswordError::InvalidTotpCode => {
                Problem::validation([FieldError::new("/totp_code", error.to_string())])
            }
            PasswordError::NotFound => not_found(),
            error => internal(error),
        })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether a recovery code is left to use; the codes themselves are never read back.
async fn recovery_status(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    let unused = services
        .recovery
        .has_unused(account_of(&principal)?)
        .await
        .map_err(internal)?;
    Ok(Json(json!({ "unused": unused })))
}

async fn recovery_codes(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let account: AccountId = services.stepped_up(&principal).await?;
    let codes = services
        .recovery
        .regenerate(account)
        .await
        .map_err(|error| match error {
            RecoveryError::NotFound => not_found(),
            error => internal(error),
        })?;
    let codes: Vec<String> = codes.iter().map(|code| display(code)).collect();
    Ok((StatusCode::CREATED, Json(json!({ "codes": codes }))).into_response())
}
