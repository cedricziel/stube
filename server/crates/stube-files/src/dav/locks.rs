//! `LOCK`, `UNLOCK` and lock-token checks (files task 23.1, design D13).

use axum::response::Response;
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_dav::{LockScope, PropName, Property, parse_lock, parse_timeout};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobOutcome};
use stube_sdk::{BoxFuture, HouseholdTx, ModuleCtx, Principal, Problem, TxScope};
use uuid::Uuid;

use crate::items::NodeItem;
use crate::names::Name;
use crate::tree::Kind;
use crate::{nodes, uploads};

use super::layout;
use super::{raw, xml};

use super::conditions::{DavIf, Submitted};

/// A proposed lock inserted alongside its resource in the same transaction.
pub(crate) struct Grant {
    pub(crate) token: Uuid,
    owner_xml: Option<String>,
    timeout: u32,
}

pub(super) async fn lock(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &HeaderMap,
    dav_if: &DavIf,
    body: axum::body::Body,
    conditions: &super::Conditions,
) -> Response {
    let Some(account) = principal.account_id() else {
        return raw(StatusCode::FORBIDDEN);
    };
    let timeout = match headers
        .get("timeout")
        .map(HeaderValue::to_str)
        .transpose()
        .ok()
        .and_then(|v| parse_timeout(v).ok())
    {
        Some(duration) => duration.as_secs(),
        None => return raw(StatusCode::BAD_REQUEST),
    };
    let Ok(body) = axum::body::to_bytes(body, stube_dav::MAX_XML_BYTES).await else {
        return raw(StatusCode::PAYLOAD_TOO_LARGE);
    };
    let proposed = if body.is_empty() {
        None
    } else {
        let request = match parse_lock(&body) {
            Ok(request) if request.scope == LockScope::Exclusive => request,
            _ => return raw(StatusCode::BAD_REQUEST),
        };
        let depth = match headers.get("depth").map(HeaderValue::to_str).transpose() {
            Ok(raw) => stube_dav::parse_depth(raw),
            Err(_) => return raw(StatusCode::BAD_REQUEST),
        };
        let Ok(depth @ (stube_dav::Depth::Zero | stube_dav::Depth::Infinity)) = depth else {
            return raw(StatusCode::BAD_REQUEST);
        };
        Some((
            depth,
            Grant {
                token: Uuid::now_v7(),
                owner_xml: request.owner,
                timeout,
            },
        ))
    };
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(p) => return raw(p.status()),
    };
    let resource = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(resource) => resource,
        Err(p) => return raw(p.status()),
    };
    let Some(resource) = resource else {
        let Some((_, grant)) = proposed else {
            return raw(StatusCode::NOT_FOUND);
        };
        return lock_null(ctx, principal, tx, segments, dav_if, &grant, conditions).await;
    };
    let Some(node) = resource.node.as_ref() else {
        return raw(StatusCode::CONFLICT);
    };
    let result = async {
        let id = nodes::node_id(&node.id)?;
        allow(ctx, &mut tx, principal, node, "edit").await?;
        lock_live_chain(&mut tx, id).await?;
        let submitted = dav_if.evaluate(ctx, &mut tx, principal).await?;
        let acquired = proposed.is_some();
        let (token, owner) = if let Some((depth, grant)) = proposed {
            if depth == stube_dav::Depth::Infinity && node.kind != "file" {
                return Ok(raw(StatusCode::BAD_REQUEST));
            }
            grant.insert(&mut tx, account.uuid(), id).await?;
            (grant.token, grant.owner_xml)
        } else {
            refresh(&mut tx, id, account.uuid(), &submitted, timeout).await?
        };
        tx.commit().await?;
        Ok::<_, Problem>(response(
            StatusCode::OK,
            acquired,
            token,
            &resource.href,
            owner.as_deref(),
            timeout,
        ))
    }
    .await;
    result.unwrap_or_else(|p| raw(p.status()))
}

async fn refresh(
    tx: &mut HouseholdTx,
    id: Uuid,
    account: Uuid,
    submitted: &Submitted,
    timeout: u32,
) -> Result<(Uuid, Option<String>), Problem> {
    let accepted: Vec<_> = submitted.iter().copied().collect();
    sqlx::query_as(
        "UPDATE m_files.dav_locks SET expires_at = clock_timestamp() + make_interval(secs => $3)
         WHERE household_id = core.current_household() AND node_id = $1 AND token = ANY($2)
         AND account_id = $4 AND expires_at > clock_timestamp() RETURNING token, owner_xml",
    )
    .bind(id)
    .bind(accepted)
    .bind(f64::from(timeout))
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::PreconditionFailed))
}

async fn lock_null(
    ctx: &ModuleCtx,
    principal: &Principal,
    mut tx: HouseholdTx,
    segments: &[String],
    dav_if: &DavIf,
    grant: &Grant,
    conditions: &super::Conditions,
) -> Response {
    let Some((name, parents)) = segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    if Name::parse(name, "/name").is_err() {
        return raw(StatusCode::BAD_REQUEST);
    }
    let result = async {
        let parent = layout::resolve(ctx, &mut tx, principal, parents, false)
            .await?
            .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::NotFound))?;
        let Some(parent_node) = parent.node.as_ref() else {
            return Ok(raw(StatusCode::CONFLICT));
        };
        let parent_id = nodes::node_id(&parent_node.id)?;
        allow(ctx, &mut tx, principal, parent_node, "edit").await?;
        tx.rollback().await?;
        let options = uploads::WriteOptions {
            parent: parent_id,
            name,
            media_type: None,
            on_conflict: crate::tree::OnConflict::Fail,
            skip_same: false,
            if_match: Some(&conditions.if_match),
            private_home_only: false,
            if_none_match: Some(&conditions.if_none_match),
        };
        let (status, _) = uploads::write_dav(
            ctx,
            principal,
            options,
            Box::pin(futures_util::stream::empty()),
            dav_if,
            Some(grant),
        )
        .await?;
        let href = format!(
            "{}/{}",
            parent.href.trim_end_matches('/'),
            super::encode(name)
        );
        Ok::<_, Problem>(response(
            status,
            true,
            grant.token,
            &href,
            grant.owner_xml.as_deref(),
            grant.timeout,
        ))
    }
    .await;
    result.unwrap_or_else(|p| raw(p.status()))
}

fn response(
    status: StatusCode,
    acquired: bool,
    token: Uuid,
    href: &str,
    owner: Option<&str>,
    timeout: u32,
) -> Response {
    let active = discovery(token, href, owner, timeout, false);
    let mut response = xml(
        status,
        format!("<D:prop xmlns:D=\"DAV:\"><D:lockdiscovery>{active}</D:lockdiscovery></D:prop>"),
    );
    if acquired && let Ok(value) = HeaderValue::from_str(&format!("<urn:uuid:{token}>")) {
        response.headers_mut().insert("lock-token", value);
    }
    response
}

impl Grant {
    pub(crate) async fn insert(
        &self,
        tx: &mut HouseholdTx,
        account: Uuid,
        id: Uuid,
    ) -> Result<(), Problem> {
        sqlx::query("DELETE FROM m_files.dav_locks WHERE household_id = core.current_household() AND node_id = $1 AND expires_at <= clock_timestamp()")
            .bind(id).execute(tx.conn()).await.map_err(|e| Problem::internal(&e))?;
        let inserted = sqlx::query("INSERT INTO m_files.dav_locks (household_id, token, node_id, depth_infinity, account_id, owner_xml, expires_at) \
            VALUES (core.current_household(), $1, $2, false, $3, $4, clock_timestamp() + make_interval(secs => $5)) \
            ON CONFLICT (household_id,node_id) DO NOTHING")
            .bind(self.token).bind(id).bind(account).bind(&self.owner_xml).bind(f64::from(self.timeout))
            .execute(tx.conn()).await.map_err(|e| Problem::internal(&e))?;
        if inserted.rows_affected() == 0 {
            return Err(locked(true));
        }
        Ok(())
    }
}

pub(super) async fn unlock(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &HeaderMap,
    dav_if: &DavIf,
) -> Response {
    let Some(token) = headers
        .get("lock-token")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix('<')?.strip_suffix('>'))
        .and_then(parse_token)
    else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Some(account) = principal.account_id() else {
        return raw(StatusCode::FORBIDDEN);
    };
    let result = async {
        let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
        let resource = layout::resolve(ctx, &mut tx, principal, segments, false)
            .await?
            .and_then(|r| r.node)
            .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::NotFound))?;
        let id = nodes::node_id(&resource.id)?;
        lock_live_chain(&mut tx, id).await?;
        dav_if.evaluate(ctx, &mut tx, principal).await?;
        let deleted = sqlx::query(
            "DELETE FROM m_files.dav_locks WHERE household_id=core.current_household() \
            AND node_id=$1 AND token=$2 AND account_id=$3 AND expires_at>clock_timestamp()",
        )
        .bind(id)
        .bind(token)
        .bind(account.uuid())
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        tx.commit().await?;
        Ok::<_, Problem>(if deleted.rows_affected() == 1 {
            StatusCode::NO_CONTENT
        } else {
            StatusCode::CONFLICT
        })
    }
    .await;
    raw(result.unwrap_or_else(|p| p.status()))
}

/// Serializes transitions even before a resource has a lock record.
pub(crate) async fn lock_node(tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
    sqlx::query_scalar::<_,Uuid>("SELECT id FROM m_files.nodes WHERE household_id=core.current_household() AND id=$1 FOR UPDATE")
        .bind(id).fetch_optional(tx.conn()).await.map_err(|e|Problem::internal(&e))?
        .ok_or_else(||Problem::core(stube_sdk::CoreProblem::NotFound))?;
    Ok(())
}

async fn lock_live_chain(tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
    use crate::tree::Chain;
    let missing = || Problem::core(stube_sdk::CoreProblem::NotFound);
    let chain = Chain::load(tx, id).await?.ok_or_else(missing)?;
    let ids: Vec<_> = chain.nodes().iter().map(|n| n.id).collect();
    // Chain::nodes starts at the leaf; membership changes lock the parent before its child.
    sqlx::query(
        "SELECT id FROM m_files.nodes
         WHERE household_id = core.current_household() AND id = ANY($1)
         ORDER BY array_position($1, id) DESC FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let live = Chain::load(tx, id).await?.ok_or_else(missing)?;
    if !live.is_live() || !live.nodes().iter().map(|n| n.id).eq(ids) {
        return Err(missing());
    }
    Ok(())
}

pub(super) async fn active_lock(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, Problem> {
    sqlx::query_as("SELECT token,account_id FROM m_files.dav_locks WHERE household_id=core.current_household() AND node_id=$1 AND expires_at>clock_timestamp()")
        .bind(id).fetch_optional(tx.conn()).await.map_err(|e|Problem::internal(&e))
}

fn locked(dav: bool) -> Problem {
    Problem::module(
        "files",
        "locked",
        if dav {
            StatusCode::LOCKED
        } else {
            StatusCode::CONFLICT
        },
        "Resource is WebDAV locked",
    )
}

pub(crate) async fn check_rest_lock(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    check_write_access(tx, principal, id, None).await
}

pub(crate) async fn check_write_access(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    submitted: Option<&Submitted>,
) -> Result<(), Problem> {
    lock_node(tx, id).await?;
    if let Some((token, owner)) = active_lock(tx, id).await? {
        check_owner(principal, owner, token, submitted)?;
    }
    Ok(())
}

fn check_owner(
    principal: &Principal,
    owner: Uuid,
    token: Uuid,
    submitted: Option<&Submitted>,
) -> Result<(), Problem> {
    if principal.account_id().map(|a| a.uuid()) != Some(owner)
        || submitted.is_some_and(|tokens| !tokens.contains(&token))
    {
        return Err(locked(submitted.is_some()));
    }
    Ok(())
}

/// The root row serializes this check with lock acquisition on any descendant.
pub(crate) async fn check_subtree(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    submitted: Option<&Submitted>,
) -> Result<Vec<Uuid>, Problem> {
    lock_node(tx, id).await?;
    let rows: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "WITH RECURSIVE tree(id) AS (
             SELECT $1::uuid UNION ALL SELECT n.id FROM m_files.nodes n
             JOIN tree ON n.parent_id = tree.id
             WHERE n.household_id = core.current_household() AND n.trashed_at IS NULL)
         SELECT l.token, l.account_id, l.expires_at > clock_timestamp()
         FROM m_files.dav_locks l JOIN tree ON tree.id = l.node_id
         WHERE l.household_id = core.current_household()",
    )
    .bind(id)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut tokens = Vec::with_capacity(rows.len());
    for (token, owner, active) in rows {
        if active {
            check_owner(principal, owner, token, submitted)?;
        }
        tokens.push(token);
    }
    Ok(tokens)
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
                     AND expires_at <= clock_timestamp()",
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
pub(super) fn empty_properties(supported: bool) -> (Property, Property) {
    (
        if supported {
            Property::xml(
                PropName::new(super::DAV, "supportedlock"),
                "<D:lockentry><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockentry>",
            )
        } else {
            Property::empty(PropName::new(super::DAV, "supportedlock"))
        },
        Property::empty(PropName::new(super::DAV, "lockdiscovery")),
    )
}

/// Lock properties for every requested node id.
pub(super) async fn properties_for_ids(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
    hrefs: &std::collections::BTreeMap<Uuid, &str>,
) -> Result<std::collections::BTreeMap<Uuid, (Property, Property)>, Problem> {
    let rows: Vec<(Uuid, Uuid, Option<String>, bool, i32)> = sqlx::query_as(
        "SELECT node_id, token, owner_xml, depth_infinity, \
                GREATEST(CEIL(EXTRACT(EPOCH FROM expires_at - clock_timestamp()))::integer, 0) \
         FROM m_files.dav_locks \
         WHERE household_id = core.current_household() AND node_id = ANY($1) AND expires_at > clock_timestamp()",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut result = std::collections::BTreeMap::new();
    for (node_id, token, owner, depth, timeout) in rows {
        let Some(href) = hrefs.get(&node_id) else {
            continue;
        };
        let discovery = Property::xml(
            PropName::new(super::DAV, "lockdiscovery"),
            discovery(
                token,
                href,
                owner.as_deref(),
                timeout.try_into().unwrap_or_default(),
                depth,
            ),
        );
        let supported = empty_properties(true).0;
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

pub(super) fn parse_token(value: &str) -> Option<Uuid> {
    value
        .strip_prefix("urn:uuid:")
        .and_then(|u| Uuid::parse_str(u).ok())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn discovery(token: Uuid, href: &str, owner: Option<&str>, timeout: u32, infinite: bool) -> String {
    let depth = if infinite { "infinity" } else { "0" };
    let owner = owner.unwrap_or_default();
    format!(
        "<D:activelock><D:locktype><D:write/></D:locktype><D:lockscope><D:exclusive/></D:lockscope><D:depth>{depth}</D:depth>{owner}<D:timeout>Second-{timeout}</D:timeout><D:locktoken><D:href>urn:uuid:{token}</D:href></D:locktoken><D:lockroot><D:href>{}</D:href></D:lockroot></D:activelock>",
        xml_escape(href)
    )
}
