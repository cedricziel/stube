//! Share links over REST (authorization tasks 11.1 and 11.2, design D13): create a
//! link that grants a share role to `core/link`, list the live links of an object or
//! the household, and revoke one.
//!
//! A link's token is 32 OS-random bytes, shown once; only its SHA-256 is stored. The
//! URL carries the token in the fragment, out of server logs. Removing the object or
//! the member that created the link revokes it in the same transaction.

use axum::Extension;
use std::sync::{Arc, LazyLock};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stube_sdk::LinkLookup;
use stube_sdk::authz::{ObjectRef, SubjectRef, SubjectType, TupleKey};
use stube_sdk::http::{HouseholdPrincipal, Json as Body};
use stube_sdk::mcp::ToolReplay;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::page::query_fingerprint;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, HouseholdId, ModuleCtx, PageRequest, Principal,
    Problem, RouteMeta, RouteSpec, ScopeLevel, TxScope,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::http::Api;
use crate::shares::ObjectDto;
use crate::write;

mod attempts;
use attempts::TRIES;
#[cfg(test)]
use attempts::Tries;
pub use attempts::{ATTEMPT_WINDOW, MAX_ATTEMPTS};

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
/// How long the hash of a new password waits for a permit before the request is
/// rate-limited.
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
    /// Limit results to links created by the authenticated account.
    #[serde(default)]
    pub mine: bool,
    /// The object whose live links to list; needs `share` on it.
    pub object: Option<String>,
    /// Several objects at once, as for `GET /shares`; one without `share` is left out.
    pub objects: Option<String>,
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
    crate::shares::guard_object_writes(&mut tx, &object);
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
    // Before the insert, so a module purge cannot miss the link and `created_at` is
    // taken under the lock (D17).
    write::lock_household(tx.conn(), household).await?;
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, password_hash, expires_at, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, clock_timestamp())",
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

struct LinkPage {
    creator: Option<Uuid>,
    fingerprint: [u8; 32],
    after: Option<Uuid>,
}

fn link_page(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &LinkQuery,
) -> Result<LinkPage, Problem> {
    let creator = if query.mine {
        Some(
            principal
                .account_id()
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?
                .uuid(),
        )
    } else {
        None
    };
    // The other queries keep the fingerprint their cursors were sealed with.
    let fingerprint = if let Some(objects) = &query.objects {
        query_fingerprint(&("objects", objects))?
    } else if let Some(id) = creator {
        query_fingerprint(&(id, &query.object))?
    } else {
        query_fingerprint(&query.object)?
    };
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
    Ok(LinkPage {
        creator,
        fingerprint,
        after,
    })
}

/// The types and ids of `query.objects` the caller may share, or `None` without `objects`.
async fn many_objects(
    api: &Api,
    tx: &mut HouseholdTx,
    principal: &Principal,
    modules: &[String],
    query: &LinkQuery,
) -> Result<Option<(Vec<String>, Vec<Uuid>)>, Problem> {
    let Some(raw) = &query.objects else {
        return Ok(None);
    };
    if query.object.is_some() || query.mine {
        return Err(Problem::validation([FieldError::new(
            "/objects",
            "`objects` goes with neither `object` nor `mine`",
        )]));
    }
    let asked = crate::shares::parse_objects(raw)?;
    let mine = crate::shares::shareable(api, tx, principal, modules, asked).await?;
    Ok(Some(
        mine.into_iter()
            .map(|object| (object.type_name, object.id))
            .unzip(),
    ))
}

/// `GET /share-links`: live links of an object or of several, the caller's own links with
/// `mine=true`, or all household links for a manager with `core:admin`.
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
    list_visible(ctx, api, principal, query, |_| true).await
}

pub(crate) async fn list_visible(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    query: &LinkQuery,
    visible: impl Fn(&str) -> bool,
) -> Result<LinksPage, Problem> {
    crate::shares::refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let LinkPage {
        creator,
        fingerprint,
        after,
    } = link_page(ctx, principal, query)?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let mut enabled = crate::shares::enabled_modules(ctx, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    let many = many_objects(api, &mut tx, principal, &enabled, query).await?;
    let objects = if many.is_some() {
        None
    } else if let Some(object) = &query.object {
        let object = crate::shares::parse_object(object)?;
        if !crate::shares::is_on(&enabled, &object) {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        api.engine()
            .access(&mut tx, principal, "share", &object)
            .await?
            .require()?;
        Some(object)
    } else if creator.is_some() {
        None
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
    enabled.retain(|module| visible(module));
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
            AND ($7::uuid IS NULL OR created_by = $7) \
            AND ($8::text[] IS NULL OR (object_type, object_id) IN \
                 (SELECT * FROM unnest($8::text[], $9::uuid[]))) \
          ORDER BY id LIMIT $6",
    )
    .bind(household)
    .bind(objects.as_ref().map(|object| &object.type_name))
    .bind(objects.as_ref().map(|object| object.id))
    .bind(&enabled)
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX) + 1)
    .bind(creator)
    .bind(many.as_ref().map(|(types, _)| types))
    .bind(many.as_ref().map(|(_, ids)| ids))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    tx.commit().await?;
    // A whole page of objects may no longer resolve. Advance over the scanned rows.
    let last = rows.last().map(|row| row.id);
    let summaries = resolve_objects(api, principal, &rows).await?;
    let mut items = Vec::new();
    for row in rows {
        // A link stays live when its creator cannot see its object any more, so their own
        // list keeps it for them to end.
        let keep_unseen = query.mine;
        if let Some(item) = link_item(row, &summaries, keep_unseen) {
            items.push(item?);
        }
    }
    let next_cursor = if more {
        last.map(|id| {
            ctx.cursors().seal(
                principal,
                LINKS_OP,
                fingerprint,
                &serde_json::json!({ "after": id.hyphenated().to_string() }),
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
/// `forbidden` for a share-link principal or a non-creator without `share`;
/// `not-found` for a link of an object the caller cannot see; and `internal` when the
/// database fails.
pub async fn revoke(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
) -> Result<(), Problem> {
    revoke_with_replay(ctx, api, principal, id, None)
        .await
        .map(|_| ())
}

pub(crate) async fn revoke_with_replay(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
    replay: Option<&ToolReplay>,
) -> Result<serde_json::Value, Problem> {
    crate::shares::refuse_link(principal)?;
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let link = parse_link_id(id).ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let modules = crate::shares::enabled_modules(ctx, household).await?;
    let mut tx = ctx.begin(&scope).await?;
    // Household lock before link row lock, the order a purge takes them in.
    write::lock_household(tx.conn(), household).await?;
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
    if !crate::shares::is_on(&modules, &object) {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    crate::shares::guard_object_writes(&mut tx, &object);
    let creator = principal
        .account_id()
        .is_some_and(|id| Some(id.uuid()) == row.created_by);
    if !creator {
        api.engine()
            .access(&mut tx, principal, "share", &object)
            .await?
            .require()?;
    }
    if replay.is_some() {
        require_share_write(
            tx.conn(),
            household,
            principal,
            &object,
            "core_revoke_share_link",
        )
        .await?;
    }
    if let Some(ToolReplay::Stored(value)) = replay {
        tx.commit().await?;
        return Ok(value.clone());
    }
    let changed = sqlx::query(
        "UPDATE core.share_links SET revoked_at = now() \
          WHERE household_id = $1 AND id = $2 AND revoked_at IS NULL",
    )
    .bind(household)
    .bind(link)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if changed.rows_affected() != 0 {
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
    }
    let result = serde_json::json!({"revoked": true});
    if let Some(replay) = replay {
        replay.complete(&mut tx, &result).await?;
    }
    tx.commit().await?;
    Ok(result)
}

// The core tool also needs write access to the target module.
// Hold the current approval through commit, even on a retry
// with a still-valid token issued before the person narrowed their grant.
pub(crate) async fn require_share_write(
    conn: &mut sqlx::PgConnection,
    household: HouseholdId,
    principal: &Principal,
    object: &ObjectRef,
    tool: &str,
) -> Result<(), Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    let account = principal.account_id().ok_or_else(forbidden)?;
    let client = principal.client_id().ok_or_else(forbidden)?;
    let (module, _) = object.type_name.split_once('/').ok_or_else(forbidden)?;
    let write = format!("{module}:write");
    if !principal.scopes().has(&write) || !principal.scopes().has("core:write") {
        return Err(forbidden());
    }
    sqlx::query(
        "SELECT 1 FROM core.mcp_approvals
          WHERE household_id = $1 AND account_id = $2 AND client_id = $3
            AND revoked_at IS NULL AND $5 = ANY(tool_snapshot)
            AND 'core:write' = ANY(scopes) AND $4 = ANY(scopes)
          FOR SHARE",
    )
    .bind(household)
    .bind(account.uuid())
    .bind(client.as_str())
    .bind(write)
    .bind(tool)
    .fetch_optional(conn)
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(forbidden)?;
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

/// Turns a row into its listing item, if its object still resolves, or `keep_unseen`
/// asks for one that says nothing about an object that does not.
fn link_item(
    row: LinkRow,
    summaries: &std::collections::BTreeMap<GlobalId, stube_sdk::ObjectSummary>,
    keep_unseen: bool,
) -> Option<Result<LinkItem, Problem>> {
    let (module, ty) = row.object_type.split_once('/')?;
    let global = GlobalId::from_parts(module, ty, row.object_id).ok()?;
    let summary = summaries.get(&global);
    if summary.is_none() && !keep_unseen {
        return None;
    }
    Some((|| {
        let object = match summary {
            Some(summary) => ObjectDto::from(summary.clone()),
            None => ObjectDto {
                id: global.to_string(),
                type_name: row.object_type.clone(),
                title: if ty == "folder" {
                    "Unavailable folder"
                } else {
                    "Unavailable item"
                }
                .to_owned(),
                subtitle: None,
                icon: ty.to_owned(),
                mime: None,
                updated_at: crate::shares::format_time(row.created_at)?,
                deep_link: String::new(),
                web_url: None,
            },
        };
        Ok(LinkItem {
            id: ObjectRef::new("core/link", row.id).to_string(),
            object,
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

/// The body of `POST /share-links/redeem`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RedeemRequest {
    /// The token from the link's fragment.
    pub token: String,
    /// The link's password, when it has one.
    #[serde(default)]
    pub password: Option<String>,
}

/// The access token a redeemed link returns.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct RedeemedToken {
    /// Relative destination for an upload-only link. Absent for viewer and editor links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submission_url: Option<String>,
    /// The bearer token, valid for at most ten minutes.
    pub access_token: String,
    /// Always `Bearer`.
    pub token_type: &'static str,
    /// The seconds the token still lasts.
    pub expires_in: i64,
    /// The linked object's global ID, which names the module that shows it.
    pub object: String,
    /// The share role the link grants.
    pub role: String,
    /// When the token expires, RFC 3339.
    pub expires_at: String,
}

/// A live link that somebody opens.
#[derive(Debug, sqlx::FromRow)]
struct Opened {
    id: Uuid,
    household_id: HouseholdId,
    object_type: String,
    object_id: Uuid,
    relation: String,
    expires_at: OffsetDateTime,
    has_password: bool,
}

/// The live link whose token has `hash`.
async fn live_link(db: &stube_db::Db, hash: &[u8; 32]) -> Result<Opened, Problem> {
    let mut tx = db
        .instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query_as(
        "SELECT id, household_id, object_type, object_id, relation, expires_at, \
                password_hash IS NOT NULL AS has_password \
           FROM core.share_links \
          WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(&hash[..])
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// `POST /share-links/redeem`: with the right password, where the link has one, returns a
/// scoped access token for the link.
///
/// # Errors
///
/// `not-found` for an unknown, expired or revoked token; `unauthenticated` with the
/// link-password challenge for a missing or wrong password; `rate-limited` past
/// [`MAX_ATTEMPTS`] in a window or when too many others try at once; and `internal`
/// when the database or the issuer fails.
pub async fn redeem(
    ctx: &ModuleCtx,
    api: &Api,
    request: &RedeemRequest,
) -> Result<RedeemedToken, Problem> {
    let issuer = Arc::clone(api.link_issuer()?);
    let db = api.db()?;
    let hash: [u8; 32] = Sha256::digest(request.token.as_bytes()).into();
    let opened = live_link(db, &hash).await?;
    // A link into a module the household turned off leads nowhere, password or not.
    let target = ObjectRef::new(opened.object_type.clone(), opened.object_id);
    if !crate::shares::module_enabled(ctx, opened.household_id, &target).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    // A link without a password has nothing to guess, so a whole family can open it at once.
    if opened.has_password {
        match request.password.as_deref() {
            Some(password) => TRIES.check(db, hash, password).await?,
            None => return Err(TRIES.ask(db, hash).await),
        }
    }
    let scopes = link_scopes(api.engine().schema(), &opened.object_type, &opened.relation);
    let link_id = GlobalId::from_parts("core", "link", opened.id)
        .map_err(|error| Problem::internal(&error))?;
    let principal = Principal::mint_link(
        link_id.clone(),
        opened.household_id,
        stube_sdk::principal::Jti::new("redeem"),
        scopes.clone(),
    );
    // Signed first: the issuer takes a connection of its own.
    let token = issuer.issue(opened.household_id, &link_id, &scopes).await?;
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let key = TupleKey::new(
        ObjectRef::new(opened.object_type.clone(), opened.object_id),
        opened.relation.clone(),
        SubjectRef::new("core/link", opened.id),
    );
    write::audit(
        tx.conn(),
        opened.household_id,
        &write::AuditActor::of(&principal),
        &write::AuditEntry {
            action: "link.redeemed",
            key: &key,
            expires_at: Some(opened.expires_at),
        },
    )
    .await?;
    tx.commit().await?;
    let submission_url = opened.object_type.split_once('/').and_then(|(module, _)| {
        scopes
            .has(&format!("{module}:submit"))
            .then(|| format!("/api/{module}/v1/submissions/{}", opened.object_id))
    });
    let (module, kind) = opened
        .object_type
        .split_once('/')
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let object = GlobalId::from_parts(module, kind, opened.object_id)
        .map_err(|error| Problem::internal(&error))?;
    Ok(RedeemedToken {
        submission_url,
        access_token: token.access_token,
        token_type: "Bearer",
        expires_in: (token.expires_at - OffsetDateTime::now_utc())
            .whole_seconds()
            .max(0),
        object: object.to_string(),
        role: opened.relation,
        expires_at: crate::shares::format_time(token.expires_at)?,
    })
}

/// Issuance and live verification must agree, including for links without read access.
fn link_scopes(
    schema: &crate::CompiledSchema,
    object_type: &str,
    relation: &str,
) -> stube_sdk::principal::Scopes {
    let module = object_type.split_once('/').map_or("", |(module, _)| module);
    let permission = schema
        .get(object_type)
        .and_then(|ty| {
            ty.def()
                .share_roles
                .iter()
                .find(|role| role.relation == relation)
        })
        .map(|role| role.implies.as_str());
    let levels: &[&str] = match permission {
        Some("submit") => &["submit"],
        Some("edit") => &["read", "write"],
        Some(_) => &["read"],
        None => &[],
    };
    levels
        .iter()
        .map(|level| format!("{module}:{level}"))
        .collect()
}

/// The link-password challenge.
fn password_required() -> Problem {
    Problem::core(CoreProblem::Unauthenticated)
        .with_header(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Stube-Link-Password realm=\"share-link\""),
        )
        .with_extension("password_required", true)
}

/// Whether `password` is the one of the Argon2id hash `stored`. The caller holds one of
/// [`PASSWORD_PERMITS`].
async fn password_matches(password: String, stored: String) -> Result<bool, Problem> {
    tokio::task::spawn_blocking(move || {
        use argon2::{Argon2, PasswordHash, PasswordVerifier};

        let Ok(hash) = PasswordHash::new(&stored) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
    .await
    .map_err(|error| Problem::internal(&error))
}

/// An unknown link id, for the verifier's link lookup.
impl LinkLookup for LinkStore {
    fn lookup<'a>(
        &'a self,
        link_id: &'a GlobalId,
    ) -> BoxFuture<'a, Result<Option<stube_sdk::LinkState>, Problem>> {
        Box::pin(async move {
            let mut tx = self
                .db
                .instance_tx()
                .await
                .map_err(|error| Problem::internal(&error))?;
            let row: Option<(
                HouseholdId,
                OffsetDateTime,
                Option<OffsetDateTime>,
                String,
                String,
            )> = sqlx::query_as(
                "SELECT household_id, expires_at, revoked_at, object_type, relation \
                       FROM core.share_links WHERE id = $1",
            )
            .bind(link_id.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit()
                .await
                .map_err(|error| Problem::internal(&error))?;
            Ok(row.map(
                |(household_id, expires_at, revoked_at, object_type, relation)| {
                    stube_sdk::LinkState::new(
                        household_id,
                        revoked_at.is_some(),
                        Some(expires_at),
                        link_scopes(&self.schema, &object_type, &relation),
                    )
                },
            ))
        })
    }
}

/// The link lookup over `core.share_links`, for identity's token verifier (R61).
#[derive(Debug, Clone)]
pub struct LinkStore {
    db: stube_db::Db,
    schema: Arc<crate::schema::CompiledSchema>,
}

impl LinkStore {
    /// The lookup over `db`, deriving scopes from `schema`.
    #[must_use]
    pub fn new(db: stube_db::Db, schema: Arc<crate::schema::CompiledSchema>) -> Self {
        Self { db, schema }
    }
}

/// `POST /share-links/redeem`.
async fn redeem_route(
    State(ctx): State<ModuleCtx>,
    Extension(api): Extension<crate::http::ApiHandle>,
    Body(request): Body<RedeemRequest>,
) -> Result<Json<RedeemedToken>, Problem> {
    Ok(Json(redeem(&ctx, api.get()?, &request).await?))
}

fn json_body(schema: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(schema))).into(),
    );
    body
}

/// The share-link routes of `/api/v1`.
#[must_use]
pub fn routes(handle: &crate::http::ApiHandle) -> Vec<RouteSpec> {
    let create_op = OperationBuilder::new()
        .operation_id(Some("createShareLink"))
        .tag("shares")
        .request_body(Some(json_body("LinkRequest")))
        .response("201", described("The link and its token", "CreatedLink"))
        .build();
    let list_op = OperationBuilder::new()
        .operation_id(Some("listShareLinks"))
        .parameter(query_parameter(
            "mine",
            "Only links created by the caller",
            Type::Boolean,
        ))
        .tag("shares")
        .parameter(query_parameter(
            "object",
            "Only live links of this object",
            Type::String,
        ))
        .parameter(query_parameter(
            "objects",
            "Live links of each of these comma-separated objects, at most 100. One the caller \
             may not share is left out, like one that does not exist",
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
    let revoke_op = OperationBuilder::new()
        .operation_id(Some("revokeShareLink"))
        .tag("shares")
        .parameter(crate::http::id_parameter("link"))
        .response(
            "204",
            stube_sdk::openapi::openapi::response::Response::new("The link is revoked"),
        )
        .build();
    let redeem_op = OperationBuilder::new()
        .operation_id(Some("redeemShareLink"))
        .tag("shares")
        .request_body(Some(json_body("RedeemRequest")))
        .response("200", described("The link's access token", "RedeemedToken"))
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/share-links/redeem",
            post(redeem_route).layer(Extension(handle.clone())),
            redeem_op,
        )
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_idempotency(stube_sdk::IdempotencyMode::None)
                .counted_per_address(),
        )
        .with_components(components.clone()),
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
        ("RedeemRequest", RedeemRequest::schema()),
        ("RedeemedToken", RedeemedToken::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex};

    use axum::http::header;
    use axum::response::IntoResponse as _;
    use sha2::{Digest, Sha256};
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, Scopes};
    use stube_sdk::time::format_description::well_known::Rfc3339;
    use stube_sdk::time::{Duration, OffsetDateTime};
    use stube_sdk::{
        AccountId, BoxFuture, CoreProblem, GlobalId, HouseholdId, ModuleCtx, ObjectSummary,
        Principal, PrincipalKind, Problem, Role,
    };
    use uuid::Uuid;

    // Password work uses a process-wide semaphore in production. Keep tests that
    // exercise it from consuming one another's two-second queue budget.
    static PASSWORD_TEST_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
        std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

    use super::{
        LinkQuery, LinkRequest, LinkStore, RedeemRequest, Tries, create, list, redeem, redeemable,
        revoke,
    };
    use crate::engine::Engine;
    use crate::http::{Api, ApiHandle};
    use crate::shares::tests::{if_match, request as share_request};
    use crate::shares::{Audience, ShareObjects, ShareUpdate};
    use crate::test_support::{Fixture, context, test_schema};
    use stube_sdk::{IssuedToken, LinkLookup, LinkTokenIssuer};

    /// A valid token attached to a redemption must not lift its per-address limit: each
    /// one may cost a password hash.
    #[test]
    fn only_redemptions_are_counted_per_address() {
        for route in super::routes(&ApiHandle::default()) {
            assert_eq!(
                route.meta.counted_per_address,
                route.path == "/share-links/redeem",
                "{}",
                route.path
            );
        }
    }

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
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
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

    fn many(objects: &[&ObjectRef]) -> LinkQuery {
        LinkQuery {
            objects: Some(
                objects
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ..LinkQuery::default()
        }
    }

    fn linked(page: &super::LinksPage) -> Vec<String> {
        page.items
            .iter()
            .map(|item| item.object.id.clone())
            .collect()
    }

    #[tokio::test]
    async fn many_objects_list_only_their_live_links() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (live, revoked, expired) = (folder(), folder(), folder());
        let owner = owner(&fx, h, &live).await;
        for other in [&revoked, &expired] {
            grant(&fx, h, &owner, &owner, other, "owner").await;
        }
        let ctx = context(&fx, &[]);
        let handle = handle(catalog(&[&live, &revoked, &expired]));
        let api = handle.get().unwrap();
        for object in [&live, &revoked, &expired] {
            let link = create(&ctx, api, &owner, &link_request(object, "viewer"))
                .await
                .unwrap();
            if object == &revoked {
                revoke(&ctx, api, &owner, &link.id).await.unwrap();
            }
        }
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        sqlx::query(
            "UPDATE core.share_links SET created_at = now() - interval '2 days', \
             expires_at = now() - interval '1 day' WHERE object_id = $1",
        )
        .bind(expired.id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let page = list(&ctx, api, &owner, &many(&[&live, &revoked, &expired]))
            .await
            .unwrap();

        assert_eq!(linked(&page), [global(&live).to_string()]);
        let json = serde_json::to_string(&page).unwrap();
        assert!(
            !json.contains("token") && !json.contains("\"url\""),
            "{json}"
        );
    }

    #[tokio::test]
    async fn many_objects_leave_out_links_the_caller_may_not_list() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (mine, seen, nowhere) = (folder(), folder(), folder());
        let alice = owner(&fx, h, &seen).await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &alice, &bob, &mine, "owner").await;
        grant(&fx, h, &alice, &bob, &seen, "viewer").await;
        let ctx = context(&fx, &[]);
        let handle = handle(catalog(&[&mine, &seen]));
        let api = handle.get().unwrap();
        create(&ctx, api, &bob, &link_request(&mine, "viewer"))
            .await
            .unwrap();
        create(&ctx, api, &alice, &link_request(&seen, "viewer"))
            .await
            .unwrap();
        let ask = async |query: LinkQuery| linked(&list(&ctx, api, &bob, &query).await.unwrap());

        assert_eq!(
            ask(many(&[&mine, &seen])).await,
            [global(&mine).to_string()]
        );
        assert_eq!(
            ask(many(&[&mine, &nowhere])).await,
            [global(&mine).to_string()]
        );
        assert_eq!(ask(many(&[&seen])).await, ask(many(&[&nowhere])).await);
        assert_eq!(ask(many(&[&seen])).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn many_objects_of_links_are_capped_and_alone() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let admin = fx.member(h, "admin").await;
        let ctx = context(&fx, &[]);
        let handle = handle(catalog(&[]));
        let api = handle.get().unwrap();
        let folders: Vec<ObjectRef> = (0..101).map(|_| folder()).collect();
        let all: Vec<&ObjectRef> = folders.iter().collect();

        assert!(list(&ctx, api, &admin, &many(&all[..100])).await.is_ok());
        for refused in [
            many(&all),
            LinkQuery {
                object: Some(folders[0].to_string()),
                ..many(&all[..1])
            },
            LinkQuery {
                mine: true,
                ..many(&all[..1])
            },
            LinkQuery {
                objects: Some("not-an-id".to_owned()),
                ..LinkQuery::default()
            },
        ] {
            let problem = list(&ctx, api, &admin, &refused).await.unwrap_err();
            assert_eq!(problem.type_uri(), CoreProblem::Validation.type_uri());
        }
    }

    #[tokio::test]
    async fn creator_can_stop_request_after_losing_share() {
        let fx = Fixture::new().await;
        let h = fx.household("Home").await;
        let f = folder();
        let alice = fx.member(h, "member").await;
        let bob = fx.member(h, "member").await;
        grant(&fx, h, &alice, &alice, &f, "owner").await;
        grant(&fx, h, &alice, &bob, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let handle = handle(catalog(&[&f]));
        let api = handle.get().unwrap();
        let link = create(&ctx, api, &alice, &link_request(&f, "uploader"))
            .await
            .unwrap();
        grant(&fx, h, &alice, &alice, &f, "viewer").await;
        let mut tx = fx.tx(h).await;
        api.engine()
            .write(
                &mut tx,
                &alice,
                &[],
                &[TupleKey::new(
                    f.clone(),
                    "owner",
                    SubjectRef::new("core/account", alice.account_id().unwrap().uuid()),
                )],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            revoke(&ctx, api, &bob, &link.id)
                .await
                .unwrap_err()
                .type_uri(),
            CoreProblem::Forbidden.type_uri()
        );
        revoke(&ctx, api, &alice, &link.id).await.unwrap();
        assert!(
            list(
                &ctx,
                api,
                &alice,
                &LinkQuery {
                    mine: true,
                    ..LinkQuery::default()
                }
            )
            .await
            .unwrap()
            .items
            .is_empty()
        );
    }

    #[tokio::test]
    async fn creator_lists_only_own_links() {
        let fx = Fixture::new().await;
        let h = fx.household("Home").await;
        let (f, g) = (folder(), folder());
        let alice = fx.member(h, "member").await;
        let bob = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let handle = handle(catalog(&[&f, &g]));
        let api = handle.get().unwrap();
        let query = LinkQuery {
            mine: true,
            ..LinkQuery::default()
        };
        for (creator, object) in [(&alice, &f), (&bob, &g)] {
            grant(&fx, h, creator, creator, object, "owner").await;
            create(&ctx, api, creator, &link_request(object, "uploader"))
                .await
                .unwrap();
        }
        let page = list(&ctx, api, &alice, &query).await.unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].object.id, f.to_string());
        assert_eq!(page.items[0].role, "uploader");
        let guest = link_principal(
            page.items[0].id.parse().unwrap(),
            h,
            ["files:submit"].into_iter().collect(),
        );
        assert_eq!(
            list(&ctx, api, &guest, &query)
                .await
                .unwrap_err()
                .type_uri(),
            CoreProblem::Forbidden.type_uri()
        );
        revoke(&ctx, api, &alice, &page.items[0].id).await.unwrap();
        assert!(
            list(&ctx, api, &alice, &query)
                .await
                .unwrap()
                .items
                .is_empty()
        );
        assert_eq!(list(&ctx, api, &bob, &query).await.unwrap().items.len(), 1);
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
    async fn a_module_turned_off_takes_no_new_link_and_no_revocation() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let api = api.get().unwrap();
        let made = create(&ctx, api, &owner, &link_request(&f, "viewer"))
            .await
            .unwrap();
        fx.turn_off(h, "files").await;

        let created = create(&ctx, api, &owner, &link_request(&f, "viewer")).await;
        let revoked = revoke(&ctx, api, &owner, &made.id).await;

        let not_found = CoreProblem::NotFound.type_uri();
        assert_eq!(created.unwrap_err().type_uri(), not_found);
        assert_eq!(revoked.unwrap_err().type_uri(), not_found);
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

    /// A link token issuer that records the scopes it was asked for.
    #[derive(Default)]
    struct FakeIssuer {
        scopes: Mutex<Vec<Scopes>>,
    }

    impl LinkTokenIssuer for FakeIssuer {
        fn issue<'a>(
            &'a self,
            _: HouseholdId,
            _: &'a GlobalId,
            scopes: &'a Scopes,
        ) -> BoxFuture<'a, Result<IssuedToken, Problem>> {
            Box::pin(async move {
                let mut recorded = self.scopes.lock().unwrap();
                recorded.push(scopes.clone());
                let serial = recorded.len();
                Ok(IssuedToken::new(
                    format!("token-{serial}"),
                    OffsetDateTime::now_utc() + Duration::minutes(10),
                ))
            })
        }
    }

    /// Issues as the server does: it reads the signing key on a connection of its own.
    struct ReadingIssuer(stube_db::Db);

    impl LinkTokenIssuer for ReadingIssuer {
        fn issue<'a>(
            &'a self,
            _: HouseholdId,
            _: &'a GlobalId,
            _: &'a Scopes,
        ) -> BoxFuture<'a, Result<IssuedToken, Problem>> {
            Box::pin(async move {
                let tx = self.0.instance_tx().await;
                tx.map_err(|error| Problem::internal(&error))?
                    .commit()
                    .await
                    .map_err(|error| Problem::internal(&error))?;
                let until = OffsetDateTime::now_utc() + Duration::minutes(10);
                Ok(IssuedToken::new("token".to_owned(), until))
            })
        }
    }

    #[tokio::test]
    async fn more_visitors_than_connections_open_a_link_at_once() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(ReadingIssuer(fx.db().clone()));
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let request = link_request(&f, "viewer");
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let visit = redeem_request(&created.token);

        // Two of the test pool's five connections are left, for as many visits as a
        // link without a password takes at once.
        let _busy = [
            fx.db().instance_tx().await.unwrap(),
            fx.db().instance_tx().await.unwrap(),
            fx.db().instance_tx().await.unwrap(),
        ];
        let visits =
            (0..crate::links::MAX_ATTEMPTS).map(|_| redeem(&ctx, api.get().unwrap(), &visit));
        let all = futures_util::future::join_all(visits);
        let opened = tokio::time::timeout(std::time::Duration::from_secs(30), all).await;
        assert!(
            opened.is_ok(),
            "the visits wait for each other's connections"
        );

        assert!(opened.unwrap().iter().all(Result::is_ok));
    }

    fn redeem_handle(
        fx: &Fixture,
        catalog: Catalog,
        engine: Arc<Engine>,
        issuer: Arc<dyn LinkTokenIssuer>,
    ) -> ApiHandle {
        let handle = ApiHandle::default();
        handle.set(
            Api::new(engine)
                .with_objects(Arc::new(catalog))
                .with_public_url("https://stube.test".to_owned())
                .with_db(fx.db().clone())
                .with_link_issuer(issuer),
        );
        handle
    }

    fn link_id(created: &super::CreatedLink) -> GlobalId {
        created.id.parse().unwrap()
    }

    fn redeem_request(token: &str) -> RedeemRequest {
        RedeemRequest {
            token: token.to_owned(),
            password: None,
        }
    }

    fn link_principal(id: GlobalId, household: HouseholdId, scopes: Scopes) -> Principal {
        Principal::mint_link(id, household, Jti::new("redeem"), scopes)
    }

    /// Sets the link row's expiry or revocation through its token hash.
    async fn expire_or_revoke(fx: &Fixture, token: &str, expire: bool) {
        use sha2::{Digest, Sha256};

        let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let mut tx = fx.test_db.db().instance_tx().await.unwrap();
        if expire {
            sqlx::query(
                "UPDATE core.share_links SET expires_at = now() - interval '1 minute' \
                  WHERE token_hash = $1",
            )
        } else {
            sqlx::query("UPDATE core.share_links SET revoked_at = now() WHERE token_hash = $1")
        }
        .bind(&hash[..])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn redeemed_token_reads_linked_album() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (f, sibling) = (folder(), folder());
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer.clone());
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        let redeemed = redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();

        assert!(redeemed.access_token.starts_with("token-"));
        let scopes = issuer.scopes.lock().unwrap()[0].clone();
        let principal = link_principal(link_id(&created), h, scopes);
        let mut tx = fx.tx(h).await;
        assert!(
            engine()
                .check(&mut tx, &principal, "view", &f)
                .await
                .unwrap()
        );
        assert!(
            !engine()
                .check(&mut tx, &principal, "view", &sibling)
                .await
                .unwrap(),
            "a link reaches only its own object"
        );
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn redeem_response_names_object_and_role() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let api = redeem_handle(
            &fx,
            catalog(&[&f]),
            engine(),
            Arc::new(FakeIssuer::default()),
        );
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        let redeemed = redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();

        assert_eq!(redeemed.token_type, "Bearer");
        assert!((590..=600).contains(&redeemed.expires_in));
        assert_eq!(redeemed.object, created.object.id);
        assert_eq!(redeemed.role, "viewer");
    }

    #[tokio::test]
    async fn link_cannot_reach_sibling_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (f, sibling) = (folder(), folder());
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f, &sibling]), engine(), issuer.clone());
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();
        let principal = link_principal(
            link_id(&created),
            h,
            issuer.scopes.lock().unwrap()[0].clone(),
        );

        let mut tx = fx.tx(h).await;
        assert!(
            !engine()
                .check(&mut tx, &principal, "view", &sibling)
                .await
                .unwrap()
        );
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn submission_issuer_needs_edit() {
        let fx = Fixture::new().await;
        let h = fx.household("Home").await;
        let f = folder();
        let admin = fx.member(h, "admin").await;
        grant(&fx, h, &admin, &admin, &f, "viewer").await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        let problem = create(
            &ctx,
            api.get().unwrap(),
            &admin,
            &link_request(&f, "uploader"),
        )
        .await
        .unwrap_err();
        assert_eq!(problem.type_uri(), CoreProblem::Forbidden.type_uri());
    }

    #[tokio::test]
    async fn submission_link_has_only_submit_scope() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let engine = engine();
        let api = redeem_handle(&fx, catalog(&[&f]), engine.clone(), issuer.clone());
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "uploader"),
        )
        .await
        .unwrap();
        redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();
        let scopes = issuer.scopes.lock().unwrap()[0].clone();
        assert_eq!(scopes.iter().collect::<Vec<_>>(), ["files:submit"]);
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());
        let live = lookup.lookup(&link_id(&created)).await.unwrap().unwrap();
        assert_eq!(live.scopes.iter().collect::<Vec<_>>(), ["files:submit"]);
        let guest = link_principal(link_id(&created), h, scopes);
        let mut tx = fx.tx(h).await;
        assert!(engine.check(&mut tx, &guest, "submit", &f).await.unwrap());
        for permission in ["view", "edit", "delete", "share"] {
            assert!(
                !engine.check(&mut tx, &guest, permission, &f).await.unwrap(),
                "{permission}"
            );
        }
        assert!(
            !engine
                .check(&mut tx, &guest, "submit", &folder())
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn viewer_link_token_has_read_scope_only() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer.clone());
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();

        let scopes = issuer.scopes.lock().unwrap()[0].clone();
        assert_eq!(scopes.iter().collect::<Vec<_>>().join(" "), "files:read");
    }

    #[tokio::test]
    async fn editor_link_token_has_write_scope() {
        use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};

        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let def = AuthzTypeDef::new("folder")
            .relation("owner", [S::ACCOUNT])
            .relation("viewer", S::SHAREES_AND_LINK)
            .relation("editor", S::SHAREES_AND_LINK)
            .permission("view", ["viewer", "edit"])
            .permission("edit", ["owner", "editor"])
            .permission("share", ["owner", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit");
        let core = crate::builtins::builtins();
        let schema = crate::schema::compile(
            core.iter()
                .map(|def| (stube_sdk::CORE_ID, def))
                .chain(std::iter::once(("files", &def))),
        )
        .unwrap();
        let engine = Arc::new(Engine::new(Arc::new(schema)));
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine, issuer.clone());
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "editor"),
        )
        .await
        .unwrap();

        redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap();

        let scopes = issuer.scopes.lock().unwrap()[0].clone();
        assert_eq!(
            scopes.iter().collect::<Vec<_>>().join(" "),
            "files:read files:write"
        );
    }

    #[tokio::test]
    async fn expired_revoked_unknown_all_404() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();

        expire_or_revoke(&fx, &created.token, true).await;
        let expired = redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap_err();
        assert_eq!(expired.type_uri(), CoreProblem::NotFound.type_uri());

        expire_or_revoke(&fx, &created.token, false).await;
        let revoked = redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap_err();
        assert_eq!(revoked.type_uri(), CoreProblem::NotFound.type_uri());

        let unknown = redeem(&ctx, api.get().unwrap(), &redeem_request("nope"))
            .await
            .unwrap_err();
        assert_eq!(unknown.type_uri(), CoreProblem::NotFound.type_uri());
    }

    /// A role only links may hold reaches no person, group or household by any path.
    #[tokio::test]
    async fn link_only_role_is_held_by_links_alone() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let print = ObjectRef::new("files/print", Uuid::now_v7());
        let owner = owner(&fx, h, &print).await;
        let member = fx.member(h, "member").await;
        let guest = fx.member(h, "guest").await;
        let api = handle(catalog(&[&print]));
        let api = api.get().unwrap();
        let ctx = context(&fx, &[]);
        let household = ObjectRef::new("core/household", h.uuid()).to_string();

        for (subject, audience) in [
            (account(&member), None),
            (account(&guest), None),
            (household, Some(Audience::Members)),
        ] {
            let mut request = share_request(&print, &subject, "peeker");
            request.audience = audience;
            let refused = crate::shares::create(&ctx, api, &owner, &request)
                .await
                .unwrap_err();
            assert_eq!(refused.type_uri(), CoreProblem::Validation.type_uri());
            assert!(
                format!("{refused:?}").contains("/role"),
                "{subject}: {refused:?}"
            );
        }
        let group = SubjectRef::new("core/group", Uuid::now_v7()).with_relation("member");
        for subject in [
            SubjectRef::new("core/account", member.account_id().unwrap().uuid()),
            group,
        ] {
            let mut tx = fx.tx(h).await;
            let tuple = TupleWrite::permanent(TupleKey::new(print.clone(), "peeker", subject));
            let written = crate::write::write(&mut tx, &test_schema(), &owner, &[tuple], &[]).await;
            assert!(written.is_err(), "the tuple itself is refused");
        }

        let normal = share_request(&print, &account(&member), "viewer");
        let share = crate::shares::create(&ctx, api, &owner, &normal)
            .await
            .unwrap();
        let change = ShareUpdate {
            role: Some("peeker".to_owned()),
            ..ShareUpdate::default()
        };
        let refused = crate::shares::update(
            &ctx,
            api,
            &owner,
            &share.id,
            &if_match(&share.etag).await,
            &change,
        )
        .await
        .unwrap_err();
        assert_eq!(refused.type_uri(), CoreProblem::Validation.type_uri());

        for role in ["peeker", "viewer"] {
            create(&ctx, api, &owner, &link_request(&print, role))
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn link_principal_cannot_share_403() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let target = AccountId::new();
        let link = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let principal = link_principal(link, h, ["files:read"].into_iter().collect());
        let mut tx = fx.tx(h).await;

        let error = crate::write::write(
            &mut tx,
            &test_schema(),
            &principal,
            &[TupleWrite::permanent(TupleKey::new(
                f,
                "viewer",
                SubjectRef::new("core/account", target.uuid()),
            ))],
            &[],
        )
        .await
        .unwrap_err();

        assert!(
            matches!(error, stube_sdk::AuthzError::Forbidden),
            "{error:?}"
        );
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn missing_or_wrong_password_401_with_www_authenticate() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();

        let missing = redeem(&ctx, api.get().unwrap(), &redeem_request(&created.token))
            .await
            .unwrap_err();
        assert_eq!(missing.type_uri(), CoreProblem::Unauthenticated.type_uri());
        assert_eq!(
            missing.extensions()["password_required"],
            serde_json::Value::Bool(true)
        );

        let mut wrong = redeem_request(&created.token);
        wrong.password = Some("wrong password!!".to_owned());
        let refused = redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap_err();
        assert_eq!(refused.type_uri(), CoreProblem::Unauthenticated.type_uri());
    }

    #[tokio::test]
    async fn sixth_attempt_429_with_retry_after() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let mut wrong = redeem_request(&created.token);
        wrong.password = Some("wrong password!!".to_owned());
        for _ in 0..super::MAX_ATTEMPTS {
            let refused = redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap_err();
            assert_eq!(refused.type_uri(), CoreProblem::Unauthenticated.type_uri());
        }

        let limited = redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap_err();
        assert_eq!(limited.type_uri(), CoreProblem::RateLimited.type_uri());
    }

    #[tokio::test]
    async fn twenty_at_once_open_a_link_without_a_password() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let request = link_request(&f, "viewer");
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let opening = redeem_request(&created.token);

        let openings = (0..20).map(|_| redeem(&ctx, api.get().unwrap(), &opening));
        let opened = futures_util::future::join_all(openings).await;

        let refused: Vec<_> = opened.into_iter().filter_map(Result::err).collect();
        assert!(refused.is_empty(), "{refused:?}");
    }

    #[tokio::test]
    async fn opening_without_a_password_is_not_a_failed_attempt() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let mut opening = redeem_request(&created.token);

        for _ in 0..=super::MAX_ATTEMPTS {
            let asked = redeem(&ctx, api.get().unwrap(), &opening)
                .await
                .unwrap_err();
            assert_eq!(asked.type_uri(), CoreProblem::Unauthenticated.type_uri());
        }

        opening.password = Some("correct horse battery".to_owned());
        redeem(&ctx, api.get().unwrap(), &opening).await.unwrap();
    }

    #[tokio::test]
    async fn a_locked_link_opens_again_once_the_window_ends() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let opening = redeem_request(&created.token);
        let mut wrong = redeem_request(&created.token);
        wrong.password = Some("wrong password!!".to_owned());
        for _ in 0..=super::MAX_ATTEMPTS {
            redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap_err();
        }
        let window = async || -> (i32, Option<OffsetDateTime>) {
            let mut tx = fx.tx(h).await;
            sqlx::query_as("SELECT failed_attempts, window_started_at FROM core.share_links")
                .fetch_one(tx.conn())
                .await
                .unwrap()
        };
        let locked_since = window().await;

        let limited = redeem(&ctx, api.get().unwrap(), &opening)
            .await
            .unwrap_err();
        assert_eq!(limited.type_uri(), CoreProblem::RateLimited.type_uri());
        assert_eq!(window().await, locked_since);

        let mut tx = fx.tx(h).await;
        sqlx::query(
            "UPDATE core.share_links SET window_started_at = now() - interval '16 minutes'",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let asked = redeem(&ctx, api.get().unwrap(), &opening)
            .await
            .unwrap_err();
        assert_eq!(asked.type_uri(), CoreProblem::Unauthenticated.type_uri());
        assert_eq!(window().await, (0, None));
        wrong.password = Some("correct horse battery".to_owned());
        redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap();
    }

    #[tokio::test]
    async fn a_request_on_an_unseen_folder_stays_listed_and_revocable() {
        let fx = Fixture::new().await;
        let h = fx.household("Home").await;
        let f = folder();
        let alice = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let seeing = handle(catalog(&[&f]));
        let upload = create(
            &ctx,
            seeing.get().unwrap(),
            &alice,
            &link_request(&f, "uploader"),
        )
        .await
        .unwrap();
        create(
            &ctx,
            seeing.get().unwrap(),
            &alice,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        // As in the trash, or out of its creator's sight: nothing resolves.
        let blind = handle(catalog(&[]));
        let mine = LinkQuery {
            mine: true,
            ..LinkQuery::default()
        };

        let page = list(&ctx, blind.get().unwrap(), &alice, &mine)
            .await
            .unwrap();

        assert_eq!(page.items.len(), 2, "{page:?}");
        assert_eq!(page.items[0].id, upload.id);
        assert_eq!(page.items[0].object.id, global(&f).to_string());
        assert_eq!(page.items[0].object.type_name, f.type_name);
        assert_eq!(page.items[0].object.title, "Unavailable folder");
        revoke(&ctx, blind.get().unwrap(), &alice, &upload.id)
            .await
            .unwrap();
        assert_eq!(
            list(&ctx, blind.get().unwrap(), &alice, &mine)
                .await
                .unwrap()
                .items
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn only_its_maker_keeps_a_link_whose_object_no_longer_resolves() {
        let fx = Fixture::new().await;
        let h = fx.household("Home").await;
        let f = folder();
        let alice = owner(&fx, h, &f).await;
        let bob = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let seeing = handle(catalog(&[&f]));
        let made = create(
            &ctx,
            seeing.get().unwrap(),
            &alice,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        // In the trash, or out of its creator's sight: nothing resolves.
        let blind = handle(catalog(&[]));
        let blind = blind.get().unwrap();
        let mine = LinkQuery {
            mine: true,
            ..LinkQuery::default()
        };
        let of_object = LinkQuery {
            object: Some(global(&f).to_string()),
            ..LinkQuery::default()
        };

        let page = list(&ctx, blind, &alice, &mine).await.unwrap();

        assert_eq!(page.items.len(), 1, "{page:?}");
        let row = &page.items[0];
        assert_eq!(row.id, made.id);
        assert_eq!(row.object.id, global(&f).to_string());
        assert_eq!(row.object.title, "Unavailable folder");
        assert_eq!(row.object.subtitle, None);
        assert_eq!(row.object.mime, None);
        assert_eq!(row.object.web_url, None);
        assert_eq!(row.object.deep_link, "");
        // Nobody else gets such a row, not even a household admin, and no other query does.
        for (who, query) in [
            (&bob, &mine),
            (&scoped(&alice), &LinkQuery::default()),
            (&alice, &of_object),
        ] {
            let page = list(&ctx, blind, who, query).await.unwrap();
            assert!(page.items.is_empty(), "{page:?}");
        }
        revoke(&ctx, blind, &alice, &made.id).await.unwrap();
        assert!(
            list(&ctx, blind, &alice, &mine)
                .await
                .unwrap()
                .items
                .is_empty()
        );
    }

    #[tokio::test]
    async fn twenty_concurrent_wrong_passwords_verify_at_most_five() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        let token = created.token;

        let mut tasks = Vec::new();
        for _ in 0..20 {
            let ctx = ctx.clone();
            let api = api.clone();
            let token = token.clone();
            tasks.push(tokio::spawn(async move {
                let mut request = redeem_request(&token);
                request.password = Some("wrong password!!".to_owned());
                redeem(&ctx, api.get().unwrap(), &request).await
            }));
        }
        let mut refused = 0;
        let mut limited = 0;
        for task in tasks {
            match task.await.unwrap().unwrap_err().type_uri() {
                "urn:stube:problem:unauthenticated" => refused += 1,
                "urn:stube:problem:rate-limited" => limited += 1,
                other => panic!("unexpected problem {other}"),
            }
        }
        assert!(refused <= super::MAX_ATTEMPTS, "{refused} verified");
        assert_eq!(refused + limited, 20);
    }

    #[tokio::test]
    async fn queue_overflow_429() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
        let ctx = context(&fx, &[]);
        let mut request = link_request(&f, "viewer");
        request.password = Some("correct horse battery".to_owned());
        let created = create(&ctx, api.get().unwrap(), &owner, &request)
            .await
            .unwrap();
        // Hold both verification permits so the next hash waits out its queue.
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let mut wrong = redeem_request(&created.token);
        wrong.password = Some("wrong password!!".to_owned());
        let limited = redeem(&ctx, api.get().unwrap(), &wrong).await.unwrap_err();
        drop((one, two));
        assert_eq!(limited.type_uri(), CoreProblem::RateLimited.type_uri());
    }

    const RIGHT: &str = "correct horse battery";
    const WRONG: &str = "wrong password!!";

    /// A link with the password [`RIGHT`], and a way to open it.
    struct Locked {
        fx: Fixture,
        household: HouseholdId,
        ctx: ModuleCtx,
        api: ApiHandle,
        token: String,
    }

    impl Locked {
        async fn new(connections: u32) -> Self {
            let fx = Fixture::with_max_connections(connections).await;
            let household = fx.household("H").await;
            let f = folder();
            let owner = owner(&fx, household, &f).await;
            let issuer = Arc::new(FakeIssuer::default());
            let api = redeem_handle(&fx, catalog(&[&f]), engine(), issuer);
            let ctx = context(&fx, &[]);
            let mut request = link_request(&f, "viewer");
            request.password = Some(RIGHT.to_owned());
            let token = create(&ctx, api.get().unwrap(), &owner, &request)
                .await
                .unwrap()
                .token;
            Self {
                fx,
                household,
                ctx,
                api,
                token,
            }
        }

        fn open(&self, password: &str) -> tokio::task::JoinHandle<u16> {
            let (ctx, api) = (self.ctx.clone(), self.api.clone());
            let mut request = redeem_request(&self.token);
            request.password = Some(password.to_owned());
            tokio::spawn(async move {
                redeem(&ctx, api.get().unwrap(), &request)
                    .await
                    .map_or_else(|problem| problem.status().as_u16(), |_| 200)
            })
        }

        /// How many of `passwords`, tried at once, got each status.
        async fn open_all(&self, passwords: &[&str]) -> BTreeMap<u16, usize> {
            let tries: Vec<_> = passwords.iter().map(|one| self.open(one)).collect();
            let mut answers = BTreeMap::new();
            for one in tries {
                *answers.entry(one.await.unwrap()).or_default() += 1;
            }
            answers
        }

        async fn taken(&self) -> i32 {
            let mut tx = self.fx.tx(self.household).await;
            sqlx::query_scalar("SELECT failed_attempts FROM core.share_links")
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        async fn until_taken(&self, places: i32) {
            let reached = async {
                while self.taken().await != places {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(10), reached)
                .await
                .unwrap_or_else(|_| panic!("never {places} places taken"));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ten_guests_open_a_link_with_the_right_password_at_once() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;

        assert_eq!(link.open_all(&[RIGHT; 10]).await, [(200, 10)].into());
        assert_eq!(link.taken().await, 0);
    }

    /// Whoever waits holds no connection, so the others and other work still get one.
    #[tokio::test(flavor = "multi_thread")]
    async fn ten_guests_at_once_need_no_more_than_two_connections() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(2).await;
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let tries: Vec<_> = (0..10).map(|_| link.open(RIGHT)).collect();
        link.until_taken(super::MAX_ATTEMPTS).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        // Five hold a place and five wait: both connections are free.
        let held = async {
            let a = link.fx.db().instance_tx().await.unwrap();
            let b = link.fx.db().instance_tx().await.unwrap();
            (a, b)
        };
        let held = tokio::time::timeout(std::time::Duration::from_secs(1), held).await;
        assert!(held.is_ok(), "a waiting try holds a connection");

        drop(held);
        drop((one, two));
        for one in tries {
            assert_eq!(one.await.unwrap(), 200);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn three_right_passwords_at_once_open_after_four_wrong_ones() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        for _ in 0..4 {
            assert_eq!(link.open(WRONG).await.unwrap(), 401);
        }

        assert_eq!(link.open_all(&[RIGHT; 3]).await, [(200, 3)].into());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fifty_wrong_passwords_at_once_check_no_more_than_five() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;

        let answers = link.open_all(&[WRONG; 50]).await;
        assert_eq!(answers, [(401, 5), (429, 45)].into());

        // Wrong tries alone hold every place, so nobody waits for one.
        let started = std::time::Instant::now();
        assert_eq!(link.open(RIGHT).await.unwrap(), 429);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    /// Without a right password in between, wrong ones never get more than their places,
    /// whatever else is under way.
    #[tokio::test(flavor = "multi_thread")]
    async fn wrong_and_right_passwords_at_once_keep_the_limit() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        for _ in 0..3 {
            assert_eq!(link.open(WRONG).await.unwrap(), 401);
        }
        // Two wrong ones take the last places, and only then does a right one ask.
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let wrong = [link.open(WRONG), link.open(WRONG)];
        link.until_taken(super::MAX_ATTEMPTS).await;
        let right = link.open(RIGHT);
        drop((one, two));

        for one in wrong {
            assert_eq!(one.await.unwrap(), 401);
        }
        assert_eq!(right.await.unwrap(), 429);
    }

    /// A right password clears what was wrong before it, not the checks still under way.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_right_password_leaves_running_checks_their_places() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        // The first in the queue is the first checked.
        let right = link.open(RIGHT);
        link.until_taken(1).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let wrong: Vec<_> = (0..4).map(|_| link.open(WRONG)).collect();
        link.until_taken(super::MAX_ATTEMPTS).await;
        drop(one);
        assert_eq!(right.await.unwrap(), 200);
        drop(two);

        for one in wrong {
            assert_eq!(one.await.unwrap(), 401);
        }
        assert_eq!(link.taken().await, 4);
        assert_eq!(
            link.open_all(&[WRONG; 5]).await,
            [(401, 1), (429, 4)].into()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_who_leaves_during_the_check_gives_the_place_back() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        // Five with a place, five that wait for one.
        let tries: Vec<_> = (0..10).map(|_| link.open(RIGHT)).collect();
        link.until_taken(super::MAX_ATTEMPTS).await;
        for one in &tries {
            one.abort();
        }
        drop((one, two));

        link.until_taken(0).await;
        assert_eq!(link.open_all(&[RIGHT; 10]).await, [(200, 10)].into());
    }

    /// Nobody learns what came of it, but it was checked.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_wrong_password_counts_although_its_sender_left() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let tries: Vec<_> = (0..5).map(|_| link.open(WRONG)).collect();
        link.until_taken(super::MAX_ATTEMPTS).await;
        for one in &tries {
            one.abort();
        }
        drop((one, two));

        assert_eq!(link.open(RIGHT).await.unwrap(), 429);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_password_nobody_checked_in_time_is_no_attempt() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        let link = Locked::new(5).await;
        let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
        let hash: [u8; 32] = Sha256::digest(link.token.as_bytes()).into();
        let tries = Tries::new(1, 1, std::time::Duration::from_millis(300));

        let busy = tries.check(link.fx.db(), hash, WRONG).await.unwrap_err();

        drop((one, two));
        assert_eq!(busy.type_uri(), CoreProblem::RateLimited.type_uri());
        assert_eq!(busy.into_response().headers()[header::RETRY_AFTER], "5");
        assert_eq!(link.taken().await, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_so_many_wait_for_a_link_and_for_all() {
        let _password_guard = PASSWORD_TEST_LOCK.lock().await;
        for (here, anywhere) in [(2, 9), (9, 2)] {
            let link = Locked::new(5).await;
            let one = super::PASSWORD_PERMITS.acquire().await.unwrap();
            let two = super::PASSWORD_PERMITS.acquire().await.unwrap();
            let hash: [u8; 32] = Sha256::digest(link.token.as_bytes()).into();
            let patience = std::time::Duration::from_secs(5);
            let tries = Arc::new(Tries::new(here, anywhere, patience));
            let open = || {
                let (tries, db) = (Arc::clone(&tries), link.fx.db().clone());
                tokio::spawn(async move { tries.check(&db, hash, RIGHT).await })
            };
            let waiting: Vec<_> = (0..7).map(|_| open()).collect();
            link.until_taken(super::MAX_ATTEMPTS).await;
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;

            let refused = open().await.unwrap().unwrap_err();
            assert_eq!(refused.type_uri(), CoreProblem::RateLimited.type_uri());
            assert_eq!(refused.into_response().headers()[header::RETRY_AFTER], "5");

            // One who leaves makes room for another.
            for one in &waiting {
                one.abort();
            }
            for one in waiting {
                let _ = one.await;
            }
            let next = open();
            drop((one, two));
            next.await.unwrap().unwrap();

            // The checks of those who left end on their own.
            let idle = async {
                while !tries.is_idle() {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(10), idle)
                .await
                .unwrap_or_else(|_| panic!("an entry stays behind"));
        }
    }

    /// The expression clippy wants when a test only needs the engine's schema.
    fn lookup_engine() -> Arc<Engine> {
        engine()
    }

    #[tokio::test]
    async fn lookup_live_link_returns_household_expiry_and_read_scope() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let engine = lookup_engine();
        let api = redeem_handle(&fx, catalog(&[&f]), Arc::clone(&engine), issuer);
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());

        let state = lookup.lookup(&link_id(&created)).await.unwrap().unwrap();

        assert_eq!(state.household_id, h);
        assert!(!state.revoked);
        assert!(state.expires_at.is_some());
        assert_eq!(
            state.scopes.iter().collect::<Vec<_>>().join(" "),
            "files:read"
        );
    }

    #[tokio::test]
    async fn lookup_revoked_link_reports_revoked() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let engine = lookup_engine();
        let api = redeem_handle(&fx, catalog(&[&f]), Arc::clone(&engine), issuer);
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        expire_or_revoke(&fx, &created.token, false).await;
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());

        let state = lookup.lookup(&link_id(&created)).await.unwrap().unwrap();

        assert!(state.revoked);
    }

    #[tokio::test]
    async fn lookup_object_removed_link_reports_revoked() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let engine = lookup_engine();
        let api = redeem_handle(&fx, catalog(&[&f]), Arc::clone(&engine), issuer);
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        let mut tx = fx.tx(h).await;
        crate::write::remove_object(&mut tx, &test_schema(), &owner, &f)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());

        let state = lookup.lookup(&link_id(&created)).await.unwrap().unwrap();

        assert!(state.revoked);
    }

    #[tokio::test]
    async fn lookup_expired_link_reports_past_expiry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let issuer = Arc::new(FakeIssuer::default());
        let engine = lookup_engine();
        let api = redeem_handle(&fx, catalog(&[&f]), Arc::clone(&engine), issuer);
        let ctx = context(&fx, &[]);
        let created = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &link_request(&f, "viewer"),
        )
        .await
        .unwrap();
        expire_or_revoke(&fx, &created.token, true).await;
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());

        let state = lookup.lookup(&link_id(&created)).await.unwrap().unwrap();

        assert!(!state.revoked);
        assert!(state.expires_at.unwrap() < OffsetDateTime::now_utc());
    }

    #[tokio::test]
    async fn lookup_unknown_link_is_none() {
        let fx = Fixture::new().await;
        let engine = lookup_engine();
        let lookup = LinkStore::new(fx.db().clone(), engine.schema_arc());
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();

        assert!(lookup.lookup(&id).await.unwrap().is_none());
    }

    /// Uses the account helper so clippy does not flag it as dead in this module.
    #[test]
    fn account_string_is_a_global_id() {
        let principal =
            Principal::mint(PrincipalKind::User, Jti::new("account"), Scopes::default())
                .with_account_id(AccountId::new());
        assert!(account(&principal).starts_with("stube:core:account:"));
    }

    #[tokio::test]
    async fn a_purge_keeps_a_link_whose_creation_began_before_it() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        // Holds the creation at its insert, after its transaction has begun.
        let mut holder = fx.test_db.db().instance_tx().await.unwrap();
        sqlx::query("LOCK TABLE core.share_links IN EXCLUSIVE MODE")
            .execute(holder.conn())
            .await
            .unwrap();
        let request = link_request(&f, "viewer");
        let creation = create(&ctx, api.get().unwrap(), &owner, &request);
        let purge = async {
            let mut tx = fx.test_db.db().instance_tx().await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(8), async {
                while !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks \
                      WHERE relation = 'core.share_links'::regclass AND NOT granted)",
                )
                .fetch_one(tx.conn())
                .await
                .unwrap()
                {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            // The purge event's `created_at`, taken after the creation began.
            let mut tx = fx.tx(h).await;
            let before: OffsetDateTime = sqlx::query_scalar("SELECT now()")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            holder.commit().await.unwrap();
            before
        };
        let (created, before) = tokio::join!(creation, purge);
        created.unwrap();

        let mut tx = fx.tx(h).await;
        crate::write::purge_module(&mut tx, &test_schema(), "files", before, 100)
            .await
            .unwrap();
        let live: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.share_links WHERE revoked_at IS NULL")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(live, 1);
    }

    /// Waits until a backend of this database is blocked on a lock.
    async fn wait_for_a_blocked_backend(fx: &Fixture) {
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            let mut conn = fx.db().pool().acquire().await.unwrap();
            while !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                  WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap()
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_creation_waiting_for_a_purge_leaves_no_live_link_stamped_before_it() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let f = folder();
        let owner = owner(&fx, h, &f).await;
        let ctx = context(&fx, &[]);
        let api = handle(catalog(&[&f]));
        // The purge holds the household lock while the creation runs.
        let mut tx = fx.tx(h).await;
        crate::write::lock_household(tx.conn(), h).await.unwrap();
        let request = link_request(&f, "viewer");
        let creation = create(&ctx, api.get().unwrap(), &owner, &request);
        let purge = async {
            wait_for_a_blocked_backend(&fx).await;
            let before: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            crate::write::purge_module(&mut tx, &test_schema(), "files", before, 100)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            before
        };
        let (created, before) = tokio::join!(creation, purge);
        created.unwrap();

        let mut tx = fx.tx(h).await;
        let survivors: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.share_links \
              WHERE revoked_at IS NULL AND created_at <= $1",
        )
        .bind(before)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(survivors, 0);
    }

    #[tokio::test]
    async fn a_revocation_and_a_purge_do_not_deadlock() {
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
        let mut tx = fx.tx(h).await;
        crate::write::lock_household(tx.conn(), h).await.unwrap();
        let revocation = revoke(&ctx, api.get().unwrap(), &owner, &created.id);
        let purge = async {
            wait_for_a_blocked_backend(&fx).await;
            let before: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            let purged =
                crate::write::purge_module(&mut tx, &test_schema(), "files", before, 100).await;
            tx.commit().await.unwrap();
            purged
        };
        let (revoked, purged) = tokio::join!(revocation, purge);

        purged.unwrap();
        revoked.unwrap();
    }
}
