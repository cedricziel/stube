//! `/admin/identity-providers` (the `federation` spec, "Upstream provider
//! configuration"): instance admins add, change and delete the upstream
//! providers people sign in through. A client secret is written, never read.
//! There is no MCP tool: `/mcp` tokens never carry `instance:admin`.

use axum::body::Bytes;
use axum::extract::Path;
use axum::routing::{get, post, put};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{CoreProblem, Principal, Problem};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{ApiHandle, ApiServices, Route, account_of, account_problem, internal, json};
use crate::federation::flow::Federation;
use crate::federation::providers::{
    NewProvider, Provider, ProviderChange, ProviderError, ProviderSettings, Providers,
};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::GET,
            "/identity-providers",
            "listIdentityProviders",
            get(list),
        ),
        (
            Method::POST,
            "/identity-providers",
            "createIdentityProvider",
            post(create),
        ),
        (
            Method::GET,
            "/identity-providers/{id}",
            "getIdentityProvider",
            get(read),
        ),
        (
            Method::PUT,
            "/identity-providers/{id}",
            "updateIdentityProvider",
            put(update),
        ),
        (
            Method::DELETE,
            "/identity-providers/{id}",
            "deleteIdentityProvider",
            axum::routing::delete(remove),
        ),
    ]
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the JSON object"
)]
#[derive(Serialize)]
struct ProviderBody {
    id: Uuid,
    slug: String,
    display_name: String,
    issuer: String,
    client_id: String,
    has_client_secret: bool,
    scopes: Vec<String>,
    enabled: bool,
    allow_account_creation: bool,
    trusted_for_auto_join: bool,
}

impl From<Provider> for ProviderBody {
    fn from(provider: Provider) -> Self {
        Self {
            id: provider.id,
            slug: provider.slug,
            display_name: provider.display_name,
            issuer: provider.issuer,
            client_id: provider.client_id,
            has_client_secret: provider.has_client_secret,
            scopes: provider.scopes,
            enabled: provider.enabled,
            allow_account_creation: provider.allow_account_creation,
            trusted_for_auto_join: provider.trusted_for_auto_join,
        }
    }
}

fn default_scopes() -> Vec<String> {
    ["openid", "profile", "email"].map(str::to_owned).into()
}

const fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewProviderBody {
    slug: String,
    display_name: String,
    issuer: String,
    client_id: String,
    #[serde(default)]
    client_secret: Option<Zeroizing<String>>,
    #[serde(default = "default_scopes")]
    scopes: Vec<String>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    allow_account_creation: bool,
    #[serde(default)]
    trusted_for_auto_join: bool,
}

/// A member that is present, `null` included, as `Some`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[expect(
    clippy::option_option,
    reason = "an absent secret stays, a null one is removed"
)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderChangeBody {
    display_name: String,
    client_id: String,
    #[serde(default, deserialize_with = "present")]
    client_secret: Option<Option<Zeroizing<String>>>,
    scopes: Vec<String>,
    enabled: bool,
    allow_account_creation: bool,
    trusted_for_auto_join: bool,
}

/// The provider service, once `principal` is an instance admin: an
/// `instance:admin` token of an account that still has the flag.
async fn admin<'a>(
    services: &'a ApiServices,
    principal: &Principal,
) -> Result<&'a Providers, Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    if principal.household_id().is_some() || !principal.is_instance_admin() {
        return Err(forbidden());
    }
    let account = services
        .accounts
        .get(account_of(principal)?)
        .await
        .map_err(account_problem)?;
    if !account.is_some_and(|account| account.instance_admin) {
        return Err(forbidden());
    }
    services
        .federation
        .as_ref()
        .map(Federation::providers)
        .ok_or_else(|| Problem::core(CoreProblem::NotReady))
}

/// [`admin`] for a change, which also needs step-up.
async fn stepped_up_admin<'a>(
    services: &'a ApiServices,
    principal: &Principal,
) -> Result<&'a Providers, Problem> {
    let providers = admin(services, principal).await?;
    services.stepped_up(principal).await?;
    Ok(providers)
}

async fn list(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let providers = admin(handle.get()?, &principal).await?;
    let items: Vec<ProviderBody> = providers
        .list()
        .await
        .map_err(provider_problem)?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(Json(json!({ "items": items })))
}

async fn create(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<(StatusCode, Json<ProviderBody>), Problem> {
    let providers = stepped_up_admin(handle.get()?, &principal).await?;
    let new: NewProviderBody = json(&body)?;
    let created = providers
        .create(NewProvider {
            slug: new.slug,
            display_name: new.display_name,
            issuer: new.issuer,
            settings: ProviderSettings {
                client_id: new.client_id,
                client_secret: new.client_secret,
                scopes: new.scopes,
                enabled: new.enabled,
                allow_account_creation: new.allow_account_creation,
                trusted_for_auto_join: new.trusted_for_auto_join,
            },
        })
        .await
        .map_err(provider_problem)?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

async fn read(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<Json<ProviderBody>, Problem> {
    let providers = admin(handle.get()?, &principal).await?;
    let provider = providers.get(id).await.map_err(provider_problem)?;
    Ok(Json(provider.into()))
}

/// `PUT /admin/identity-providers/{id}`: replaces every setting but the
/// secret, which nobody can read back to resend: absent, it stays.
async fn update(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<ProviderBody>, Problem> {
    let providers = stepped_up_admin(handle.get()?, &principal).await?;
    let change: ProviderChangeBody = json(&body)?;
    let changed = providers
        .update(
            id,
            ProviderChange {
                display_name: Some(change.display_name),
                client_id: Some(change.client_id),
                client_secret: change.client_secret,
                scopes: Some(change.scopes),
                enabled: Some(change.enabled),
                allow_account_creation: Some(change.allow_account_creation),
                trusted_for_auto_join: Some(change.trusted_for_auto_join),
            },
        )
        .await
        .map_err(provider_problem)?;
    Ok(Json(changed.into()))
}

async fn remove(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let providers = stepped_up_admin(handle.get()?, &principal).await?;
    providers.delete(id).await.map_err(provider_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The problem for a refused provider operation.
fn provider_problem(error: ProviderError) -> Problem {
    match error {
        ProviderError::Validation { pointer, message } => {
            Problem::validation([FieldError::new(pointer, message)])
        }
        ProviderError::Discovery(error) => {
            Problem::validation([FieldError::new("/issuer", error.to_string())])
        }
        ProviderError::SlugTaken | ProviderError::IssuerTaken | ProviderError::InUse => {
            Problem::core(CoreProblem::Conflict).with_detail(error.to_string())
        }
        ProviderError::NotFound => Problem::core(CoreProblem::NotFound),
        error @ (ProviderError::Seal(_) | ProviderError::Db(_)) => internal(error),
    }
}
