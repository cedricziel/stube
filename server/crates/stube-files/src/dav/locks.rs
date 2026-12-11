//! `LOCK`, `UNLOCK` and lock-token checks (files task 23.1, design D13).

use axum::response::Response;
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_dav::{
    IfHeader, IfTerm, LockScope, PropName, Property, parse_if, parse_lock, parse_timeout,
};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobOutcome};
use stube_sdk::{BoxFuture, HouseholdTx, ModuleCtx, Principal, Problem, TxScope};
use uuid::Uuid;

use crate::items::NodeItem;
use crate::names::Name;
use crate::tree::Kind;
use crate::{nodes, uploads};

use super::layout::{self, Resource};
use super::{raw, xml};

/// Adds or refreshes the exclusive write lock for one resource.
pub(super) async fn lock(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &HeaderMap,
    body: &[u8],
) -> Response {
    let request = if body.is_empty() {
        None
    } else {
        match parse_lock(body) {
            Ok(request) if request.scope == LockScope::Exclusive => Some(request),
            _ => return raw(StatusCode::BAD_REQUEST),
        }
    };
    if principal.account_id().is_none() {
        return raw(StatusCode::FORBIDDEN);
    }
    let Ok(timeout) = headers
        .get("timeout")
        .and_then(|value| value.to_str().ok())
        .map_or_else(|| parse_timeout(None), |value| parse_timeout(Some(value)))
    else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw(problem.status()),
    };
    let existing = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(resource) => resource,
        Err(problem) => return raw(problem.status()),
    };
    let Some(resource) = existing else {
        return lock_null(
            ctx,
            principal,
            tx,
            LockNullSetup {
                segments,
                scope,
                headers,
                request,
                timeout: timeout.as_secs(),
            },
        )
        .await;
    };
    create_lock(
        ctx,
        principal,
        tx,
        &resource,
        LockSetup {
            headers,
            request,
            timeout: timeout.as_secs(),
            created: false,
        },
    )
    .await
}

struct LockNullSetup<'a> {
    segments: &'a [String],
    scope: TxScope,
    headers: &'a HeaderMap,
    request: Option<stube_dav::LockRequest>,
    timeout: u32,
}

async fn lock_null(
    ctx: &ModuleCtx,
    principal: &Principal,
    mut tx: HouseholdTx,
    setup: LockNullSetup<'_>,
) -> Response {
    let LockNullSetup {
        segments,
        scope,
        headers,
        request,
        timeout,
    } = setup;
    let Some(request) = request else {
        return raw(StatusCode::NOT_FOUND);
    };
    let Some((name, parent_segments)) = segments.split_last() else {
        return raw(StatusCode::NOT_FOUND);
    };
    if Name::parse(name, "/name").is_err() {
        return raw(StatusCode::BAD_REQUEST);
    }
    let Some(parent) = (match layout::resolve(ctx, &mut tx, principal, parent_segments, false).await
    {
        Ok(parent) => parent,
        Err(problem) => return raw(problem.status()),
    }) else {
        return raw(StatusCode::NOT_FOUND);
    };
    let Some(parent_node) = parent.node.as_ref() else {
        return raw(StatusCode::CONFLICT);
    };
    let Ok(parent_id) = nodes::node_id(&parent_node.id) else {
        return raw(StatusCode::NOT_FOUND);
    };
    if let Err(problem) = allow(ctx, &mut tx, principal, parent_node, "edit").await {
        return raw(problem.status());
    }
    if let Err(problem) = tx.rollback().await {
        return raw(problem.status());
    }
    let body = Box::pin(futures_util::stream::empty());
    let (status, node) = match uploads::write(
        ctx,
        principal,
        parent_id,
        name,
        None,
        crate::tree::OnConflict::Fail,
        body,
    )
    .await
    {
        Ok(result) => result,
        Err(problem) => return raw(problem.status()),
    };
    let resource = Resource {
        href: format!(
            "{}/{}",
            parent.href.trim_end_matches('/'),
            super::encode(name)
        ),
        name: name.clone(),
        node: Some(node),
        children: Vec::new(),
    };
    let tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw(problem.status()),
    };
    create_lock(
        ctx,
        principal,
        tx,
        &resource,
        LockSetup {
            headers,
            request: Some(request),
            timeout,
            created: status == StatusCode::CREATED,
        },
    )
    .await
}

struct LockSetup<'a> {
    headers: &'a HeaderMap,
    request: Option<stube_dav::LockRequest>,
    timeout: u32,
    created: bool,
}

async fn create_lock(
    ctx: &ModuleCtx,
    principal: &Principal,
    mut tx: HouseholdTx,
    resource: &Resource,
    setup: LockSetup<'_>,
) -> Response {
    let LockSetup {
        headers,
        request,
        timeout,
        created,
    } = setup;
    let Some(node) = resource.node.as_ref() else {
        return raw(StatusCode::CONFLICT);
    };
    let id = match nodes::node_id(&node.id) {
        Ok(id) => id,
        Err(problem) => return raw(problem.status()),
    };
    if let Err(problem) = allow(ctx, &mut tx, principal, node, "edit").await {
        return raw(problem.status());
    }
    let token = if let Some(request) = request.as_ref() {
        acquire_lock(&mut tx, principal, id, request, timeout).await
    } else {
        refresh_lock(&mut tx, principal, id, headers, &resource.href, timeout).await
    };
    let token = match token {
        Ok(token) => token,
        Err(response) => return response,
    };
    if let Err(problem) = tx.commit().await {
        return raw(problem.status());
    }
    let body = lock_response(token, resource.href.as_str(), timeout);
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let mut response = xml(status, body);
    if let Ok(value) = HeaderValue::from_str(&format!("<urn:uuid:{token}>")) {
        response.headers_mut().insert("lock-token", value);
    }
    response
}

async fn refresh_lock(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    headers: &HeaderMap,
    href: &str,
    timeout: u32,
) -> Result<Uuid, Response> {
    let Some(token) = if_token(headers, href).and_then(|token| parse_token(&token)) else {
        return Err(raw(StatusCode::BAD_REQUEST));
    };
    let updated = sqlx::query(
        "UPDATE m_files.dav_locks SET expires_at = now() + make_interval(secs => $3) \
         WHERE household_id = core.current_household() AND node_id = $1 AND token = $2 \
           AND expires_at > now() AND account_id = $4",
    )
    .bind(id)
    .bind(token)
    .bind(i32::try_from(timeout).unwrap_or(3600))
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => Ok(token),
        Ok(_) => Err(raw(StatusCode::LOCKED)),
        Err(error) => Err(raw(Problem::internal(&error).status())),
    }
}

async fn acquire_lock(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    request: &stube_dav::LockRequest,
    timeout: u32,
) -> Result<Uuid, Response> {
    let expired = sqlx::query(
        "DELETE FROM m_files.dav_locks WHERE household_id = core.current_household() \
         AND node_id = $1 AND expires_at <= now()",
    )
    .bind(id)
    .execute(tx.conn())
    .await;
    if let Err(error) = expired {
        return Err(raw(Problem::internal(&error).status()));
    }
    let existing: Option<Uuid> = match sqlx::query_scalar(
        "SELECT token FROM m_files.dav_locks WHERE household_id = core.current_household() \
         AND node_id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    {
        Ok(existing) => existing,
        Err(error) => return Err(raw(Problem::internal(&error).status())),
    };
    if existing.is_some() {
        return Err(raw(StatusCode::LOCKED));
    }
    let token = Uuid::now_v7();
    let owner = lock_owner_xml(request.owner.as_deref());
    let insert = sqlx::query(
        "INSERT INTO m_files.dav_locks \
         (household_id, token, node_id, depth_infinity, account_id, owner_xml, expires_at) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
    )
    .bind(token)
    .bind(id)
    .bind(false)
    .bind(principal.account_id().map(|account| account.uuid()))
    .bind(owner)
    .bind(i32::try_from(timeout).unwrap_or(3600))
    .execute(tx.conn())
    .await;
    if let Err(error) = insert {
        let unique = matches!(&error, sqlx::Error::Database(database) if database.code().as_deref() == Some("23505"));
        return Err(raw(if unique {
            StatusCode::LOCKED
        } else {
            Problem::internal(&error).status()
        }));
    }
    Ok(token)
}

/// Releases the lock named by `Lock-Token`.
pub(super) async fn unlock(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &HeaderMap,
) -> Response {
    let Some(token) = headers
        .get("lock-token")
        .and_then(|value| value.to_str().ok())
        .and_then(parse_token)
    else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw(problem.status()),
    };
    let Some(resource) = (match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(resource) => resource,
        Err(problem) => return raw(problem.status()),
    }) else {
        return raw(StatusCode::NOT_FOUND);
    };
    let Some(node) = resource.node else {
        return raw(StatusCode::NOT_FOUND);
    };
    let id = match nodes::node_id(&node.id) {
        Ok(id) => id,
        Err(problem) => return raw(problem.status()),
    };
    let result = sqlx::query(
        "DELETE FROM m_files.dav_locks WHERE household_id = core.current_household() \
         AND node_id = $1 AND token = $2 AND expires_at > now()",
    )
    .bind(id)
    .bind(token)
    .execute(tx.conn())
    .await;
    match result {
        Ok(result) if result.rows_affected() == 1 => match tx.commit().await {
            Ok(()) => raw(StatusCode::NO_CONTENT),
            Err(problem) => raw(problem.status()),
        },
        Ok(_) => raw(StatusCode::CONFLICT),
        Err(error) => raw(Problem::internal(&error).status()),
    }
}

/// Checks a `WebDAV` write's `If` state tokens against the live lock on its target.
pub(super) async fn authorize_write(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &HeaderMap,
) -> Option<Response> {
    let Ok(scope) = TxScope::from_principal(principal) else {
        return Some(raw(StatusCode::FORBIDDEN));
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return Some(raw(problem.status())),
    };
    let resource = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return None,
        Err(problem) => return Some(raw(problem.status())),
    };
    let node = resource.node?;
    let id = match nodes::node_id(&node.id) {
        Ok(id) => id,
        Err(problem) => return Some(raw(problem.status())),
    };
    let Ok(tokens) = write_tokens(headers, &resource.href) else {
        return Some(raw(StatusCode::BAD_REQUEST));
    };
    match check_webdav_lock(&mut tx, id, &tokens).await {
        Ok(true) => None,
        Ok(false) => Some(raw(StatusCode::LOCKED)),
        Err(problem) => Some(raw(problem.status())),
    }
}

/// Allows an account's own lock, otherwise refuses a REST or shared-service write.
pub(crate) async fn check_rest_lock(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    check_write_access(tx, principal, id, &[]).await
}

/// Checks a lock against the account or state tokens on a `WebDAV` write.
pub(crate) async fn check_write_access(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    tokens: &[String],
) -> Result<(), Problem> {
    let account = principal.account_id().map(|value| value.uuid());
    let lock: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT token, account_id FROM m_files.dav_locks \
         WHERE household_id = core.current_household() AND node_id = $1 \
           AND expires_at > now()",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if lock.is_some_and(|(token, owner)| {
        account != Some(owner) && !tokens.iter().any(|value| parse_token(value) == Some(token))
    }) {
        Err(Problem::module(
            "files",
            "locked",
            StatusCode::CONFLICT,
            "Resource is WebDAV locked",
        ))
    } else {
        Ok(())
    }
}

/// State tokens accepted on a `WebDAV` write's `If` header.
pub(crate) fn write_tokens(headers: &HeaderMap, href: &str) -> Result<Vec<String>, ()> {
    let Some(value) = headers.get("if") else {
        return Ok(Vec::new());
    };
    let value = value.to_str().map_err(|_| ())?;
    let parsed = parse_if(value).map_err(|_| ())?;
    let lists = match parsed {
        IfHeader::Untagged(lists) => lists,
        IfHeader::Tagged(tags) => tags
            .into_iter()
            .filter(|tag| tag.resource.ends_with(href))
            .flat_map(|tag| tag.lists)
            .collect(),
    };
    Ok(lists
        .into_iter()
        .flat_map(|list| list.0)
        .filter_map(|condition| match (condition.negated, condition.term) {
            (false, IfTerm::StateToken(token)) => Some(token),
            _ => None,
        })
        .collect())
}

async fn check_webdav_lock(
    tx: &mut HouseholdTx,
    id: Uuid,
    tokens: &[String],
) -> Result<bool, Problem> {
    let row: Option<Uuid> = sqlx::query_scalar(
        "SELECT token FROM m_files.dav_locks WHERE household_id = core.current_household() \
         AND node_id = $1 AND expires_at > now()",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(row.is_none_or(|token| tokens.iter().any(|value| parse_token(value) == Some(token))))
}

/// The recurring job kind that removes expired `WebDAV` locks.
pub(crate) const LOCK_SWEEP_JOB: &str = "files.dav-lock-sweep";

/// Removes expired locks from the current household.
#[derive(Debug)]
pub(crate) struct LockSweep;

impl JobHandler for LockSweep {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async move {
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(module) = crate::jobs::module_context() else {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PAYLOAD_INVALID),
                };
            };
            let result = async {
                let mut tx = module.begin(&scope).await?;
                sqlx::query(
                    "DELETE FROM m_files.dav_locks WHERE household_id = core.current_household() \
                     AND expires_at <= now()",
                )
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
                tx.commit().await
            }
            .await;
            match result {
                Ok(()) => JobOutcome::Done,
                Err(_) => JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("lock-sweep-failed").unwrap_or(ErrorCode::PAYLOAD_INVALID),
                },
            }
        })
    }
}

/// The supported lock entry and empty lock discovery for synthetic resources.
pub(super) fn empty_properties() -> (Property, Property) {
    (
        Property::xml(
            PropName::new(super::DAV, "supportedlock"),
            "<D:lockentry><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockentry>",
        ),
        Property::empty(PropName::new(super::DAV, "lockdiscovery")),
    )
}

/// Lock properties for every requested node id.
pub(super) async fn properties_for_ids(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
) -> Result<std::collections::BTreeMap<Uuid, (Property, Property)>, Problem> {
    let rows: Vec<(Uuid, Uuid, Option<String>, bool, i32)> = sqlx::query_as(
        "SELECT node_id, token, owner_xml, depth_infinity, \
                GREATEST(CEIL(EXTRACT(EPOCH FROM expires_at - now()))::integer, 0) \
         FROM m_files.dav_locks \
         WHERE household_id = core.current_household() AND node_id = ANY($1) AND expires_at > now()",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut result = std::collections::BTreeMap::new();
    for (node_id, token, owner, depth, timeout) in rows {
        let depth = if depth { "infinity" } else { "0" };
        let owner = owner.unwrap_or_default();
        let discovery = Property::xml(
            PropName::new(super::DAV, "lockdiscovery"),
            format!(
                "<D:activelock><D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope><D:depth>{depth}</D:depth>{owner}<D:timeout>Second-{timeout}</D:timeout><D:locktoken><D:href>urn:uuid:{token}</D:href></D:locktoken></D:activelock>"
            ),
        );
        let supported = empty_properties().0;
        result.insert(node_id, (supported, discovery));
    }
    Ok(result)
}

async fn allow(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    node: &NodeItem,
    action: &str,
) -> Result<(), Problem> {
    let id = nodes::node_id(&node.id)?;
    let object = ObjectRef::new(
        if node.kind == "folder" {
            Kind::Folder.type_name()
        } else {
            Kind::File.type_name()
        },
        id,
    );
    ctx.authz()?
        .access(tx, principal, action, &object)
        .await?
        .require()?;
    Ok(())
}

fn if_token(headers: &HeaderMap, href: &str) -> Option<String> {
    let value = headers.get("if")?.to_str().ok()?;
    let parsed = parse_if(value).ok()?;
    match parsed {
        IfHeader::Untagged(lists) => {
            lists
                .into_iter()
                .flat_map(|list| list.0)
                .find_map(|condition| {
                    if condition.negated {
                        return None;
                    }
                    match condition.term {
                        IfTerm::StateToken(token) => Some(token),
                        IfTerm::EntityTag(_) => None,
                    }
                })
        }
        IfHeader::Tagged(tags) => tags
            .into_iter()
            .find(|tag| tag.resource.ends_with(href))
            .and_then(|tag| {
                tag.lists
                    .into_iter()
                    .flat_map(|list| list.0)
                    .find_map(|condition| match condition.term {
                        IfTerm::StateToken(token) if !condition.negated => Some(token),
                        _ => None,
                    })
            }),
    }
}

fn parse_token(value: &str) -> Option<Uuid> {
    let value = value.trim();
    let value = value.strip_prefix('<').unwrap_or(value);
    let value = value.strip_suffix('>').unwrap_or(value);
    let token = value.strip_prefix("urn:uuid:")?;
    Uuid::parse_str(token).ok()
}

fn lock_owner_xml(owner: Option<&str>) -> Option<String> {
    owner.map(|owner| format!("<D:owner>{}</D:owner>", xml_escape(owner)))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn lock_response(token: Uuid, href: &str, timeout: u32) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:prop xmlns:D=\"DAV:\"><D:lockdiscovery><D:activelock><D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope><D:depth>0</D:depth><D:timeout>Second-{timeout}</D:timeout><D:locktoken><D:href>urn:uuid:{token}</D:href></D:locktoken><D:lockroot><D:href>{}</D:href></D:lockroot></D:activelock></D:lockdiscovery></D:prop>",
        xml_escape(href)
    )
}
