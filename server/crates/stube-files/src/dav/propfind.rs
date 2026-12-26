//! `PROPFIND` (files task 21.2, design D13): `Depth: 0` and `1`, `allprop`, `propname`
//! and `prop`, the live properties, the stored dead ones and `stube:id`.

use std::collections::BTreeMap;

use http::StatusCode;
use stube_dav::{Multistatus, PropFindMode, PropName, PropStat, Property, Response};
use stube_sdk::db::sqlx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{ETag, HouseholdTx, ModuleCtx, Principal, Problem, StorageSpace, TxScope};
use uuid::Uuid;

use super::layout::{self, Resource};
use super::{dav, raw, stube, xml};

/// Serves `PROPFIND` on `segments`.
pub(super) async fn handle(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &http::HeaderMap,
    body: &[u8],
) -> axum::response::Response {
    let depth = match headers
        .get("depth")
        .map(|value| value.to_str().map(str::trim))
    {
        // RFC 4918 §9.1: an omitted `Depth` means infinity, which this server refuses.
        None => return finite_depth(),
        Some(Ok("0")) => Depth::Zero,
        Some(Ok("1")) => Depth::One,
        Some(Ok(infinity)) if infinity.eq_ignore_ascii_case("infinity") => return finite_depth(),
        // A malformed or non-text header is the caller's mistake.
        Some(_) => return raw(StatusCode::BAD_REQUEST),
    };
    let Ok(find) = stube_dav::parse_propfind(body) else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw(status_of(&problem)),
    };
    let resource =
        match layout::resolve(ctx, &mut tx, principal, segments, depth == Depth::One).await {
            Ok(Some(resource)) => resource,
            Ok(None) => return raw(StatusCode::NOT_FOUND),
            Err(problem) => return raw(status_of(&problem)),
        };
    let mut hrefs = BTreeMap::new();
    if let Some(id) = resource.node.as_ref().and_then(|node| uuid_of(&node.id)) {
        hrefs.insert(id, resource.href.as_str());
    }
    for child in &resource.children {
        if let Some(id) = child.node.as_ref().and_then(|node| uuid_of(&node.id)) {
            hrefs.insert(id, child.href.as_str());
        }
    }
    let ids: Vec<_> = hrefs.keys().copied().collect();
    let dead = match dead_properties(&mut tx, &ids).await {
        Ok(dead) => dead,
        Err(problem) => return raw(status_of(&problem)),
    };
    let locks = match super::locks::properties_for_ids(&mut tx, &ids, &hrefs).await {
        Ok(locks) => locks,
        Err(problem) => return raw(status_of(&problem)),
    };
    if tx.commit().await.is_err() {
        return raw(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let managed = (resource.is_collection() && is_managed(resource.node.as_ref()))
        || resource
            .children
            .iter()
            .any(|child| child.collection && is_managed(child.node.as_ref()));
    let space = if managed {
        storage_space(ctx, &scope, &find.mode).await
    } else {
        None
    };
    let mut document = Multistatus::new();
    document.push(response_of(&resource, &find.mode, &dead, &locks, space));
    for child in &resource.children {
        document.push(child_response(child, &find.mode, &dead, &locks, space));
    }
    xml(StatusCode::MULTI_STATUS, document.render())
}

/// The storage behind the collections, read only when `mode` names it: RFC 4331 §3
/// keeps the quota properties out of `allprop`. A failed lookup costs the two
/// properties, never the listing.
async fn storage_space(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mode: &PropFindMode,
) -> Option<StorageSpace> {
    let asked = match mode {
        PropFindMode::AllProp => false,
        PropFindMode::PropName => true,
        PropFindMode::Prop(wanted) => wanted
            .iter()
            .any(|name| name.namespace == super::DAV && name.name.starts_with("quota-")),
    };
    if !asked {
        return None;
    }
    let found = match ctx.blobs() {
        Ok(blobs) => blobs.space(scope).await.map_err(|e| e.to_string()),
        Err(error) => Err(error.to_string()),
    };
    found.unwrap_or_else(|error| {
        tracing::warn!(%error, "the storage figures are unavailable");
        None
    })
}

/// Whether the blob store holds what is below `node`: a mount's room is its own disk's,
/// which the store's figures say nothing about.
fn is_managed(node: Option<&crate::items::NodeItem>) -> bool {
    node.is_none_or(|node| node.origin != "external")
}

/// The `403` for an infinite-depth `PROPFIND` (RFC 4918 §9.1).
fn finite_depth() -> axum::response::Response {
    let body = stube_dav::error_body("propfind-finite-depth").unwrap_or_default();
    xml(StatusCode::FORBIDDEN, body)
}

/// How deep a `PROPFIND` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// The resource alone.
    Zero,
    /// The resource and its children.
    One,
}

/// The stored dead properties of one node.
type DeadProperties = BTreeMap<Uuid, Vec<(PropName, String)>>;
type LockProperties = BTreeMap<Uuid, (Property, Property)>;

pub(super) fn is_live_property(name: &PropName) -> bool {
    (name.namespace == super::DAV
        && matches!(
            name.name.as_str(),
            "resourcetype"
                | "displayname"
                | "getcontentlength"
                | "getcontenttype"
                | "getetag"
                | "getlastmodified"
                | "creationdate"
                | "supportedlock"
                | "lockdiscovery"
                | "quota-available-bytes"
                | "quota-used-bytes"
        ))
        || (name.namespace == super::STUBE_NS && name.name == "id")
}

/// The `dav_props` rows of `ids`, grouped by node.
async fn dead_properties(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<DeadProperties, Problem> {
    if ids.is_empty() {
        return Ok(DeadProperties::new());
    }
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT node_id, namespace, name, value FROM m_files.dav_props \
         WHERE household_id = core.current_household() AND node_id = ANY($1) \
         ORDER BY namespace, name",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let mut props: DeadProperties = BTreeMap::new();
    for (id, namespace, name, value) in rows {
        props
            .entry(id)
            .or_default()
            .push((PropName::new(namespace, name), value));
    }
    Ok(props)
}

/// The `response` of the resource itself.
fn response_of(
    resource: &Resource,
    mode: &PropFindMode,
    dead: &DeadProperties,
    locks: &LockProperties,
    space: Option<StorageSpace>,
) -> Response {
    let href = resource.href.clone();
    Response::props(
        href,
        propstats(
            &resource.name,
            resource.node.as_ref(),
            resource.is_collection(),
            dead,
            mode,
            locks,
            space,
        ),
    )
}

/// The `response` of one child.
fn child_response(
    child: &layout::Child,
    mode: &PropFindMode,
    dead: &DeadProperties,
    locks: &LockProperties,
    space: Option<StorageSpace>,
) -> Response {
    Response::props(
        child.href.clone(),
        propstats(
            &child.name,
            child.node.as_ref(),
            child.collection,
            dead,
            mode,
            locks,
            space,
        ),
    )
}

/// The `propstat`s for one resource: the properties it answers under `200`, and the ones
/// it does not have under `404`.
fn propstats(
    name: &str,
    node: Option<&crate::items::NodeItem>,
    collection: bool,
    dead: &DeadProperties,
    mode: &PropFindMode,
    locks: &LockProperties,
    space: Option<StorageSpace>,
) -> Vec<PropStat> {
    let lock_properties = node
        .and_then(|node| uuid_of(&node.id))
        .and_then(|id| locks.get(&id))
        .cloned()
        .unwrap_or_else(|| super::locks::empty_properties(node.is_some()));
    let mut properties = properties(name, node, collection, dead, &lock_properties);
    if let Some(space) = space.filter(|_| collection && is_managed(node)) {
        for (property, bytes) in [
            ("quota-available-bytes", space.available),
            ("quota-used-bytes", space.used),
        ] {
            let property = dav(property);
            properties.push((
                property.clone(),
                Property::text(property, bytes.to_string()),
            ));
        }
    }
    match mode {
        PropFindMode::AllProp => vec![PropStat::ok(
            properties
                .into_iter()
                .map(|(_, property)| property)
                .collect(),
        )],
        PropFindMode::PropName => vec![PropStat::ok(
            properties
                .into_iter()
                .map(|(name, _)| Property::empty(name))
                .collect(),
        )],
        PropFindMode::Prop(wanted) => {
            let mut found = Vec::new();
            let mut missing = Vec::new();
            for wanted in wanted {
                match properties.iter().find(|(name, _)| name == wanted) {
                    Some((_, property)) => found.push(property.clone()),
                    None => missing.push(Property::empty(wanted.clone())),
                }
            }
            let mut stats = Vec::new();
            if !found.is_empty() {
                stats.push(PropStat::ok(found));
            }
            if !missing.is_empty() {
                stats.push(PropStat::failed(StatusCode::NOT_FOUND, missing));
            }
            stats
        }
    }
}

/// Every property of the resource, in a stable order: the live ones, then the dead ones
/// stored for its node.
fn properties(
    name: &str,
    node: Option<&crate::items::NodeItem>,
    collection: bool,
    dead: &DeadProperties,
    locks: &(Property, Property),
) -> Vec<(PropName, Property)> {
    let mut properties = live_properties(name, node, collection, locks);
    if let Some(node) = node
        && let Some(id) = uuid_of(&node.id)
        && let Some(stored) = dead.get(&id)
    {
        // A value stored before these names became live must not stand in for the figure.
        for (name, value) in stored.iter().filter(|(name, _)| !is_quota_property(name)) {
            properties.push((name.clone(), Property::text(name.clone(), value.as_str())));
        }
    }
    properties
}

/// Whether `name` is one of the two RFC 4331 properties.
fn is_quota_property(name: &PropName) -> bool {
    name.namespace == super::DAV
        && matches!(
            name.name.as_str(),
            "quota-available-bytes" | "quota-used-bytes"
        )
}

/// The live properties of the resource, in a stable order.
fn live_properties(
    name: &str,
    node: Option<&crate::items::NodeItem>,
    collection: bool,
    locks: &(Property, Property),
) -> Vec<(PropName, Property)> {
    let mut properties = Vec::new();
    if collection {
        properties.push((
            dav("resourcetype"),
            Property::xml(dav("resourcetype"), "<D:collection/>"),
        ));
    } else {
        properties.push((dav("resourcetype"), Property::empty(dav("resourcetype"))));
    }
    if !name.is_empty() {
        properties.push((dav("displayname"), Property::text(dav("displayname"), name)));
    }
    if let Some(node) = node {
        if node.kind == "file" {
            if let Some(size) = node.size {
                properties.push((
                    dav("getcontentlength"),
                    Property::text(dav("getcontentlength"), size.to_string()),
                ));
            }
            if let Some(media_type) = &node.media_type {
                properties.push((
                    dav("getcontenttype"),
                    Property::text(dav("getcontenttype"), media_type.as_str()),
                ));
            }
        }
        properties.push((dav("getetag"), Property::text(dav("getetag"), etag(node))));
        properties.push((
            dav("getlastmodified"),
            Property::text(dav("getlastmodified"), http_date(node.modified_at)),
        ));
        properties.push((
            dav("creationdate"),
            Property::text(dav("creationdate"), creation_date(node.created_at)),
        ));
        properties.push((stube("id"), Property::text(stube("id"), node.id.as_str())));
    }
    properties.push((dav("supportedlock"), locks.0.clone()));
    properties.push((dav("lockdiscovery"), locks.1.clone()));
    properties
}

/// The `getetag` value of a node: the strong `ETag` of what the node represents, so a
/// conditional `GET` with it succeeds. A file's representation is its content, whose
/// validator is the content version; a folder has only its metadata version.
pub(super) fn etag(node: &crate::items::NodeItem) -> String {
    let version = if node.kind == "file" {
        node.content_version
    } else {
        node.version
    };
    ETag::strong(u64::try_from(version).unwrap_or_default())
        .header_value()
        .to_str()
        .unwrap_or("\"\"")
        .to_owned()
}

/// IMF-fixdate, the `getlastmodified` format of RFC 9110 §5.6.7.
const IMF_FIXDATE: &[time::format_description::FormatItem<'static>] = time::macros::format_description!(
    "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
);

/// RFC 9110 IMF-fixdate of `at`.
fn http_date(at: OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(IMF_FIXDATE)
        .unwrap_or_else(|_| "Thu, 01 Jan 1970 00:00:00 GMT".to_owned())
}

/// RFC 3339 `creationdate` of `at`.
fn creation_date(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// The node id of a global ID, `stube:files:file:<uuid>` → the uuid.
fn uuid_of(global: &str) -> Option<Uuid> {
    Uuid::parse_str(global.rsplit(':').next()?).ok()
}

/// The status of a problem that escaped into a raw route.
fn status_of(problem: &Problem) -> StatusCode {
    problem.status()
}
