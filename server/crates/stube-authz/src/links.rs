//! Share links over REST (authorization tasks 11.1 and 11.2, design D13): create a
//! link that grants a share role to `core/link`, list the live links of an object or
//! the household, and revoke one.
//!
//! A link's token is 32 OS-random bytes, shown once; only its SHA-256 is stored. The
//! URL carries the token in the fragment, out of server logs. Removing the object or
//! the member that created the link revokes it in the same transaction.

use axum::Extension;
use std::sync::LazyLock;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stube_sdk::authz::{ObjectRef, SubjectRef, SubjectType, TupleKey};
use stube_sdk::http::{HouseholdPrincipal, Json as Body};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::page::query_fingerprint;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{
    CoreProblem, FieldError, GlobalId, HouseholdId, ModuleCtx, PageRequest, Principal, Problem,
    RouteMeta, RouteSpec, ScopeLevel, TxScope,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::http::Api;
use crate::shares::ObjectDto;
use crate::write;

/// The operation link cursors are sealed for (R30).
const LINKS_OP: &str = "authz.share-links";

/// The default lifetime of a link.
pub const DEFAULT_LIFETIME: Duration = Duration::days(7);
/// The longest lifetime a link may be given.
pub const MAX_LIFETIME: Duration = Duration::days(365);

/// The token's entropy, in bytes.
const TOKEN_BYTES: usize = 32;
/// Link passwords run at most this many Argon2id hashes at once (RFC 9106 §4's second
/// parameter set holds 64 MiB each).
static PASSWORD_PERMITS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));
/// How long a password hash waits for a permit before the request is rate-limited.
const PASSWORD_QUEUE: std::time::Duration = std::time::Duration::from_secs(2);
/// The shortest link password, in characters.
pub const MIN_PASSWORD_CHARS: usize = 12;
/// The longest link password, in characters.
pub const MAX_PASSWORD_CHARS: usize = 128;

/// The body of `POST /share-links`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkRequest {
    /// The object, as a global ID.
    pub object: String,
    /// The declared share role, e.g. `viewer`.
    pub role: String,
    /// When the link expires; defaults to seven days and is at most 365 days ahead.
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Protects redemption; the server stores only its Argon2id hash.
    #[serde(default)]
    pub password: Option<String>,
}

/// A link as its creation returns it: the only time the token appears.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CreatedLink {
    /// The link id, `stube:core:link:<uuid>`.
    pub id: String,
    /// `<public_url>/s/#<token>`; the token is in the fragment.
    pub url: String,
    /// The secret, shown once.
    pub token: String,
    /// The linked object.
    pub object: ObjectDto,
    /// The share role the link grants.
    pub role: String,
    /// When it expires, RFC 3339.
    pub expires_at: String,
    /// Whether redemption needs the password.
    pub has_password: bool,
}

/// One live link.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct LinkItem {
    /// The link id.
    pub id: String,
    /// The linked object.
    pub object: ObjectDto,
    /// The share role it grants.
    pub role: String,
    /// When it expires, RFC 3339.
    pub expires_at: String,
    /// Whether redemption needs a password.
    pub has_password: bool,
    /// When it was created, RFC 3339.
    pub created_at: String,
    /// The account that created it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

/// One page of live links.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct LinksPage {
    /// The links.
    pub items: Vec<LinkItem>,
    /// The cursor of the next page; null on the last page.
    pub next_cursor: Option<String>,
}

/// The query of `GET /share-links`.
#[derive(Debug, Default, Deserialize)]
pub struct LinkQuery {
    /// The object whose live links to list; needs `share` on it.
    pub object: Option<String>,
    /// The `next_cursor` of the previous page.
    #[serde(flatten)]
    pub page: PageRequest,
}

/// `POST /share-links`: creates a link granting a share role.
///
/// # Errors
///
/// `forbidden` for a share-link principal, or without `share` or the permission the
/// role implies; `not-found` for an object the caller cannot see; `validation` for a
/// malformed object, role or expiry; and `internal` when the database or randomness
/// fails.
pub async fn create(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    request: &LinkRequest,
) -> Result<CreatedLink, Problem> {
    crate::shares::refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let (object, role, expires_at, summary) = target(ctx, api, principal, request).await?;
    // The hash is expensive and holds 64 MiB: do it before a pooled transaction is
    // checked out, bounded by [`PASSWORD_PERMITS`].
    let password_hash = match request.password.as_deref() {
        Some(password) => Some(hash_password(password.to_owned()).await?),
        None => None,
    };
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    api.engine()
        .access(&mut tx, principal, "share", &object)
        .await?
        .require()?;
    if !api
        .engine()
        .check(&mut tx, principal, &role.implies, &object)
        .await?
    {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let link = Uuid::now_v7();
    let (token, token_hash) = mint_token()?;
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, password_hash, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(link)
    .bind(household)
    .bind(&object.type_name)
    .bind(object.id)
    .bind(&role.relation)
    .bind(&token_hash[..])
    .bind(password_hash.as_deref())
    .bind(expires_at)
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let key = TupleKey::new(
        object.clone(),
        role.relation.clone(),
        SubjectRef::new("core/link", link),
    );
    write::write(
        &mut tx,
        api.engine().schema(),
        principal,
        &[stube_sdk::authz::TupleWrite {
            key: key.clone(),
            expires_at: Some(expires_at),
        }],
        &[],
    )
    .await?;
    write::audit(
        tx.conn(),
        household,
        &write::AuditActor::of(principal),
        &write::AuditEntry {
            action: "link.created",
            key: &key,
            expires_at: Some(expires_at),
        },
    )
    .await?;
    let public_url = api.public_url()?.to_owned();
    let url = format!("{}/s/#{token}", public_url.trim_end_matches('/'));
    let created = CreatedLink {
        id: ObjectRef::new("core/link", link).to_string(),
        url,
        token,
        object: ObjectDto::from(summary),
        role: role.relation.clone(),
        expires_at: crate::shares::format_time(expires_at)?,
        has_password: password_hash.is_some(),
    };
    tx.commit().await?;
    Ok(created)
}

/// The object, role and expiry a link request asks for.
async fn target(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    request: &LinkRequest,
) -> Result<
    (
        ObjectRef,
        stube_sdk::authz::ShareRole,
        OffsetDateTime,
        stube_sdk::ObjectSummary,
    ),
    Problem,
> {
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let object = crate::shares::parse_object(&request.object)?;
    if !crate::shares::module_enabled(ctx, household, &object).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let global = GlobalId::try_from(&object).map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let summaries = api
        .objects()?
        .resolve(principal, std::slice::from_ref(&global))
        .await?;
    let summary = summaries
        .into_iter()
        .find(|summary| summary.id == global)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let role = crate::shares::share_role(api.engine(), &object, &request.role)?.clone();
    let accepts_link = api
        .engine()
        .schema()
        .get(&object.type_name)
        .and_then(|ty| ty.relation(&role.relation))
        .is_some_and(|relation| relation.allowed.contains(&SubjectType::LINK));
    if !accepts_link {
        return Err(Problem::validation([FieldError::new(
            "/role",
            "the role cannot be held by a share link",
        )]));
    }
    let expires_at = parse_expiry(request.expires_at.as_deref())?;
    Ok((object, role, expires_at, summary))
}

/// `GET /share-links`: the live links of `object`, or with no object the household's
/// live links for a manager with `core:admin`.
///
/// # Errors
///
/// `forbidden` for a share-link principal, without `share` on the object, or without
/// household `manage` and scope `core:admin`; `not-found` for an object the caller
/// cannot see; `validation` for a malformed object or cursor; and `internal` when the
/// database fails.
pub async fn list(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    query: &LinkQuery,
) -> Result<LinksPage, Problem> {
    crate::shares::refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let fingerprint = query_fingerprint(&query.object)?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, LINKS_OP, fingerprint, cursor)?;
            keyset["after"]
                .as_str()
                .and_then(|after| Uuid::parse_str(after).ok())
                .ok_or_else(crate::shares::invalid_cursor)
        })
        .transpose()?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let objects = if let Some(object) = &query.object {
        let object = crate::shares::parse_object(object)?;
        if !crate::shares::module_enabled(ctx, household, &object).await? {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        api.engine()
            .access(&mut tx, principal, "share", &object)
            .await?
            .require()?;
        Some(object)
    } else {
        let household_object = ObjectRef::new("core/household", household.uuid());
        api.engine()
            .access(&mut tx, principal, "manage", &household_object)
            .await?
            .require()?;
        if !principal.scopes().has("core:admin") {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        None
    };
    let enabled = crate::shares::enabled_modules(ctx, household).await?;
    let mut rows: Vec<LinkRow> = sqlx::query_as(
        "SELECT id, object_type, object_id, relation, password_hash IS NOT NULL AS has_password, \
                expires_at, created_by, created_at \
           FROM core.share_links \
          WHERE household_id = $1 \
            AND ($2::text IS NULL OR object_type = $2) \
            AND ($3::uuid IS NULL OR object_id = $3) \
            AND revoked_at IS NULL AND expires_at > now() \
            AND split_part(object_type, '/', 1) = ANY($4::text[]) \
            AND ($5::uuid IS NULL OR id > $5) \
          ORDER BY id LIMIT $6",
    )
    .bind(household)
    .bind(objects.as_ref().map(|object| &object.type_name))
    .bind(objects.as_ref().map(|object| object.id))
    .bind(&enabled)
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    tx.commit().await?;
    let summaries = resolve_objects(api, principal, &rows).await?;
    let mut items = Vec::new();
    for row in rows {
        if let Some(item) = link_item(row, &summaries) {
            items.push(item?);
        }
    }
    let next_cursor = if more {
        items.last().map(|last| {
            ctx.cursors().seal(
                principal,
                LINKS_OP,
                fingerprint,
                &serde_json::json!({ "after": last_id(&last.id)? }),
            )
        })
    } else {
        None
    };
    let next_cursor = next_cursor.transpose()?;
    Ok(LinksPage { items, next_cursor })
}

/// `DELETE /share-links/{id}`: revokes a live link.
///
/// # Errors
///
/// `forbidden` for a share-link principal or without `share` on the object;
/// `not-found` for a link of an object the caller cannot see; and `internal` when the
/// database fails.
pub async fn revoke(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
) -> Result<(), Problem> {
    crate::shares::refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let link = parse_link_id(id).ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let row: Option<LinkRow> = sqlx::query_as(
        "SELECT id, object_type, object_id, relation, password_hash IS NOT NULL AS has_password, \
                expires_at, created_by, created_at \
           FROM core.share_links WHERE household_id = $1 AND id = $2",
    )
    .bind(household)
    .bind(link)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let object = ObjectRef::new(row.object_type.clone(), row.object_id);
    if !crate::shares::module_enabled(ctx, household, &object).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    api.engine()
        .access(&mut tx, principal, "share", &object)
        .await?
        .require()?;
    sqlx::query(
        "UPDATE core.share_links SET revoked_at = now() \
          WHERE household_id = $1 AND id = $2 AND revoked_at IS NULL",
    )
    .bind(household)
    .bind(link)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let key = TupleKey::new(
        object,
        row.relation.clone(),
        SubjectRef::new("core/link", link),
    );
    write::write(
        &mut tx,
        api.engine().schema(),
        principal,
        &[],
        std::slice::from_ref(&key),
    )
    .await?;
    write::audit(
        tx.conn(),
        household,
        &write::AuditActor::of(principal),
        &write::AuditEntry {
            action: "link.revoked",
            key: &key,
            expires_at: Some(row.expires_at),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Whether the link is still redeemable: the row exists, is unrevoked and unexpired.
///
/// # Errors
///
/// `internal` when the database fails.
pub async fn redeemable(
    ctx: &ModuleCtx,
    principal: &Principal,
    household: HouseholdId,
    link: Uuid,
) -> Result<bool, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let live: Option<bool> = sqlx::query_scalar(
        "SELECT revoked_at IS NULL AND expires_at > now() FROM core.share_links \
          WHERE household_id = $1 AND id = $2",
    )
    .bind(household)
    .bind(link)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.rollback().await?;
    Ok(live.unwrap_or(false))
}

/// One stored live link.
#[derive(Debug, sqlx::FromRow)]
struct LinkRow {
    id: Uuid,
    object_type: String,
    object_id: Uuid,
    relation: String,
    has_password: bool,
    expires_at: OffsetDateTime,
    created_by: Option<Uuid>,
    created_at: OffsetDateTime,
}

/// Turns a row into its listing item, if its object still resolves.
fn link_item(
    row: LinkRow,
    summaries: &std::collections::BTreeMap<GlobalId, stube_sdk::ObjectSummary>,
) -> Option<Result<LinkItem, Problem>> {
    let (module, ty) = row.object_type.split_once('/')?;
    let global = GlobalId::from_parts(module, ty, row.object_id).ok()?;
    let summary = summaries.get(&global)?;
    Some((|| {
        Ok(LinkItem {
            id: ObjectRef::new("core/link", row.id).to_string(),
            object: ObjectDto::from(summary.clone()),
            role: row.relation,
            expires_at: crate::shares::format_time(row.expires_at)?,
            has_password: row.has_password,
            created_at: crate::shares::format_time(row.created_at)?,
            created_by: row
                .created_by
                .map(|account| ObjectRef::new("core/account", account).to_string()),
        })
    })())
}

/// The summaries of the rows' objects, by global id.
async fn resolve_objects(
    api: &Api,
    principal: &Principal,
    rows: &[LinkRow],
) -> Result<std::collections::BTreeMap<GlobalId, stube_sdk::ObjectSummary>, Problem> {
    let unique: std::collections::BTreeSet<GlobalId> = rows
        .iter()
        .filter_map(|row| {
            let (module, ty) = row.object_type.split_once('/')?;
            GlobalId::from_parts(module, ty, row.object_id).ok()
        })
        .collect();
    if unique.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let ids: Vec<GlobalId> = unique.into_iter().collect();
    let summaries = api.objects()?.resolve(principal, &ids).await?;
    Ok(summaries
        .into_iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect())
}

/// The expiry of a request: seven days when absent, at most [`MAX_LIFETIME`] ahead.
fn parse_expiry(raw: Option<&str>) -> Result<OffsetDateTime, Problem> {
    let now = OffsetDateTime::now_utc();
    let Some(raw) = raw else {
        return Ok(now + DEFAULT_LIFETIME);
    };
    let at = OffsetDateTime::parse(raw, &Rfc3339).map_err(|_| expiry_invalid())?;
    if at <= now || at > now + MAX_LIFETIME {
        return Err(expiry_invalid());
    }
    Ok(at)
}

fn expiry_invalid() -> Problem {
    Problem::validation([FieldError::new(
        "/expires_at",
        "the expiry must be an RFC 3339 instant in the future and at most 365 days ahead",
    )])
}

/// A fresh token and the SHA-256 stored for it.
fn mint_token() -> Result<(String, [u8; 32]), Problem> {
    use base64::Engine as _;

    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|error| Problem::internal(&error))?;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    Ok((token, hash))
}

/// Argon2id over `password` with RFC 9106 §4's second recommended parameter set.
async fn hash_password(password: String) -> Result<String, Problem> {
    let length = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&length) {
        return Err(Problem::validation([FieldError::new(
            "/password",
            "a link password has between 12 and 128 characters",
        )]));
    }
    let permit = tokio::time::timeout(PASSWORD_QUEUE, PASSWORD_PERMITS.acquire())
        .await
        .map_err(|_| Problem::core(CoreProblem::RateLimited))?
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
    let hashed = tokio::task::spawn_blocking(move || {
        use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version};

        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|error| Problem::internal(&error))?;
        let params = Params::new(64 * 1024, 3, 4, None).map_err(|e| Problem::internal(&e))?;
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|e| Problem::internal(&e))
    })
    .await
    .map_err(|error| Problem::internal(&error))??;
    drop(permit);
    Ok(hashed)
}

/// The link id a request names.
fn parse_link_id(raw: &str) -> Option<Uuid> {
    let id = raw.parse::<GlobalId>().ok()?;
    (id.module() == "core" && id.type_name() == "link").then_some(id.uuid())
}

/// The uuid at the end of a link id.
fn last_id(id: &str) -> Result<Uuid, Problem> {
    id.rsplit(':')
        .next()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(crate::shares::invalid_cursor)
}

/// `POST /share-links`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Body(request): Body<LinkRequest>,
) -> Result<impl IntoResponse, Problem> {
    let link = create(&ctx, api.get()?, &principal, &request).await?;
    Ok((StatusCode::CREATED, Json(link)))
}

/// `GET /share-links`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Query(query): Query<LinkQuery>,
) -> Result<Json<LinksPage>, Problem> {
    Ok(Json(list(&ctx, api.get()?, &principal, &query).await?))
}

/// `DELETE /share-links/{id}`.
async fn revoke_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    revoke(&ctx, api.get()?, &principal, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The share-link routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &crate::http::ApiHandle) -> Vec<RouteSpec> {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference("LinkRequest"))).into(),
    );
    let create_op = OperationBuilder::new()
        .operation_id(Some("createShareLink"))
        .tag("shares")
        .request_body(Some(body))
        .response("201", described("The link and its token", "CreatedLink"))
        .build();
    let list_op = OperationBuilder::new()
        .operation_id(Some("listShareLinks"))
        .tag("shares")
        .parameter(query_parameter(
            "object",
            "Only live links of this object",
            Type::String,
        ))
        .parameter(query_parameter(
            "cursor",
            "The previous page's cursor",
            Type::String,
        ))
        .parameter(query_parameter("limit", "The page size", Type::Integer))
        .response("200", described("The live links", "LinksPage"))
        .build();
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The link id".to_owned());
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let revoke_op = OperationBuilder::new()
        .operation_id(Some("revokeShareLink"))
        .tag("shares")
        .parameter(id)
        .response(
            "204",
            stube_sdk::openapi::openapi::response::Response::new("The link is revoked"),
        )
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/share-links",
            post(create_route).layer(Extension(handle.clone())),
            create_op,
        )
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_idempotency(stube_sdk::IdempotencyMode::ReplaySealed),
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/share-links",
            get(list_route).layer(Extension(handle.clone())),
            list_op,
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/share-links/{id}",
            delete(revoke_route).layer(Extension(handle.clone())),
            revoke_op,
        )
        .with_components(components),
    ]
}

/// An optional query parameter.
fn query_parameter(name: &str, description: &str, ty: Type) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Query;
    parameter.required = Required::False;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(ty).build()).into());
    parameter
}

/// A `$ref` to the schema `name` in [`components`].
fn reference(name: &str) -> Ref {
    Ref::from_schema_name(name)
}

/// A JSON response carrying the schema `name`.
fn described(description: &str, name: &str) -> stube_sdk::openapi::openapi::response::Response {
    let mut response = stube_sdk::openapi::openapi::response::Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(name))).into(),
    );
    response
}

/// The schemas the operations reference.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("LinkRequest", LinkRequest::schema()),
        ("CreatedLink", CreatedLink::schema()),
        ("LinkItem", LinkItem::schema()),
        ("LinksPage", LinksPage::schema()),
        ("ObjectDto", ObjectDto::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, Scopes};
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::time::format_description::well_known::Rfc3339;
    use stube_sdk::{
        AccountId, BoxFuture, CoreProblem, GlobalId, HouseholdId, ObjectSummary, Principal,
        PrincipalKind, Problem, Role,
    };
    use uuid::Uuid;

    use super::{LinkQuery, LinkRequest, create, list, redeemable, revoke};
    use crate::engine::Engine;
    use crate::http::{Api, ApiHandle};
    use crate::shares::ShareObjects;
    use crate::test_support::{Fixture, context, test_schema};

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn global(object: &ObjectRef) -> GlobalId {
        GlobalId::try_from(object).unwrap()
    }

    fn engine() -> Arc<Engine> {
        Arc::new(Engine::new(Arc::new(test_schema())))
    }

    /// A resolver that knows the given ids.
    struct Catalog {
        known: BTreeSet<GlobalId>,
    }

    impl ShareObjects for Catalog {
        fn resolve<'a>(
            &'a self,
            _: &'a Principal,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            Box::pin(async move {
                Ok(ids
                    .iter()
                    .filter(|id| self.known.contains(*id))
                    .map(|id| {
                        ObjectSummary::new(
                            id.clone(),
                            format!("{}/{}", id.module(), id.type_name()),
                            "A folder",
                            "folder",
                            OffsetDateTime::now_utc(),
                            format!("/files/folder/{}", id.uuid()),
                        )
                    })
                    .collect())
            })
        }
    }

    fn catalog(objects: &[&ObjectRef]) -> Catalog {
        Catalog {
            known: objects.iter().map(|object| global(object)).collect(),
        }
    }

    fn handle(catalog: Catalog) -> ApiHandle {
        let handle = ApiHandle::default();
        handle.set(
            Api::new(engine())
                .with_objects(Arc::new(catalog))
                .with_public_url("https://stube.test".to_owned()),
        );
        handle
    }

    fn link_request(object: &ObjectRef, role: &str) -> LinkRequest {
        LinkRequest {
            object: object.to_string(),
            role: role.to_owned(),
            expires_at: None,
            password: None,
        }
    }

    fn account(principal: &Principal) -> String {
        ObjectRef::new("core/account", principal.account_id().unwrap().uuid()).to_string()
    }

    async fn grant(
        fx: &Fixture,
        household: HouseholdId,
        actor: &Principal,
        member: &Principal,
        object: &ObjectRef,
        relation: &str,
    ) {
        let mut tx = fx.tx(household).await;
        crate::write::write(
            &mut tx,
            &test_schema(),
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                object.clone(),
                relation,
                SubjectRef::new("core/account", member.account_id().unwrap().uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// An owner on `object`, so they may share and create links.
    async fn owner(fx: &Fixture, household: HouseholdId, object: &ObjectRef) -> Principal {
        let owner = fx.member(household, "owner").await;
        grant(fx, household, &owner, &owner, object, "owner").await;
        owner
    }

    /// The principal with its account and household but admin scopes.
    fn scoped(principal: &Principal) -> Principal {
        Principal::mint(
            PrincipalKind::User,
            Jti::new("scoped"),
            ["core:read", "core:write", "core:admin"]
                .into_iter()
                .collect::<Scopes>(),
        )
        .with_account_id(principal.account_id().unwrap())
        .with_household_id(principal.household_id().unwrap())
        .with_membership_role(Role::Admin)
    }

    fn link_uuid(id: &str) -> Uuid {
        id.rsplit(':').next().unwrap().parse().unwrap()
    }

    #[tokio::test]
    async fn create_returns_256_bit_token_fragment_url_and_7_day_expiry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));

        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        assert_eq!(created.token.len(), 43, "32 bytes base64url, unpadded");
        assert_eq!(
            created.url,
            format!("https://stube.test/s/#{}", created.token)
        );
        assert!(!created.has_password);
        let now = OffsetDateTime::now_utc();
        let expires = OffsetDateTime::parse(&created.expires_at, &Rfc3339).unwrap();
        let days = (expires - now).whole_days();
        assert!((6..=7).contains(&days), "seven days ahead, got {days}");
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        let hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM core.share_links")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(hash.len(), 32);
        assert_ne!(hash, created.token.as_bytes());
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn create_without_share_permission_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));

        let problem = create(&ctx, api.get().unwrap(), &bob, &link_request(&f, "viewer"))
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn password_outside_the_bounds_is_400() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let mut request = link_request(&f, "viewer");
        request.password = Some("too-short".to_owned());

        let problem = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap_err();

        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/password");
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM core.share_links")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(rows, 0);
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn link_password_is_hashed_not_stored_plain() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());

        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();

        assert!(created.has_password);
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM core.share_links")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let hash = hash.unwrap();
        assert!(hash.starts_with("$argon2id$"), "{hash}");
        assert!(!hash.contains("correct horse"));
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn deleted_object_link_redeem_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        let link = link_uuid(&created.id);

        let mut tx = fx.tx(h).await;
        crate::write::remove_object(&mut tx, &test_schema(), &owner, &f)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert!(
            !redeemable(&ctx, &owner, h, link).await.unwrap(),
            "a removed object's link is not redeemable"
        );
    }

    #[tokio::test]
    async fn removed_member_links_revoked() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &f, "owner").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        create(&ctx, api.get().unwrap(), &bob, &link_request(&f, "viewer"))
            .await
            .unwrap();

        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(h)
            .bind(bob.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        let revoked: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT revoked_at FROM core.share_links")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert!(revoked.is_some(), "the departed member's link is revoked");
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn listing_never_contains_token() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        let page = list(
            &ctx,
            api.get().unwrap(),
            &owner,
            &LinkQuery {
                object: Some(f.to_string()),
                ..LinkQuery::default()
            },
        )
        .await
        .unwrap();

        let json = serde_json::to_string(&page).unwrap();
        assert_eq!(page.items.len(), 1, "{page:?}");
        assert!(!json.contains("token"), "{json}");
        assert!(!json.contains("\"url\""), "{json}");
    }

    #[tokio::test]
    async fn admin_lists_all_household_links() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (f, g) = (folder(), folder());
        let owner = owner(&fx, h, &f).await;
        grant(&fx, h, &owner, &owner, &g, "owner").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f, &g]));
        for object in [&f, &g] {
            create(
                &ctx,
                api.get().unwrap(),
                &owner,
                &link_request(object, "viewer"),
            )
            .await
            .unwrap();
        }
        let scoped = scoped(&owner);

        let page = list(&ctx, api.get().unwrap(), &scoped, &LinkQuery::default())
            .await
            .unwrap();

        assert_eq!(page.items.len(), 2, "{page:?}");
    }

    #[tokio::test]
    async fn member_household_listing_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let member = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[]));

        let problem = list(&ctx, api.get().unwrap(), &member, &LinkQuery::default())
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn member_without_rights_revoke_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let admin = fx.member(h, "admin").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &admin, &bob, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        let problem = revoke(&ctx, api.get().unwrap(), &bob, &created.id)
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn invisible_object_revoke_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let carol = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        let problem = revoke(&ctx, api.get().unwrap(), &carol, &created.id)
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), CoreProblem::NotFound.type_uri());
    }

    /// Uses the account helper so clippy does not flag it as dead in this module.
    #[test]
    fn account_string_is_a_global_id() {
        let principal =
            Principal::mint(PrincipalKind::User, Jti::new("account"), Scopes::default())
                .with_account_id(AccountId::new());
        assert!(account(&principal).starts_with("stube:core:account:"));
    }
}
