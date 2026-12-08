//! `PROPFIND` (files task 21.2, design D13): `Depth: 0` and `1`, `allprop`, `propname`
//! and `prop`, the live properties and `stube:id`.

use stube_dav::{Multistatus, PropFindMode, PropStat, Property, Response};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{ETag, ModuleCtx, Principal, Problem, TxScope};

use super::layout::{self, Resource};
use super::{dav, raw, stube, xml};
use http::StatusCode;
use stube_dav::PropName;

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
        .and_then(|value| value.to_str().ok())
        .unwrap_or("1")
    {
        "0" => Depth::Zero,
        "1" | "" => Depth::One,
        "infinity" => {
            // RFC 4918 §9.1: a server that refuses infinite depth says so with
            // `propfind-finite-depth`.
            let body = stube_dav::error_body("propfind-finite-depth").unwrap_or_default();
            return xml(StatusCode::FORBIDDEN, body);
        }
        _ => return raw(StatusCode::BAD_REQUEST),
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
    let resource = match layout::resolve(ctx, &mut tx, principal, segments).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return raw(StatusCode::NOT_FOUND),
        Err(problem) => return raw(status_of(&problem)),
    };
    if tx.commit().await.is_err() {
        return raw(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let mut document = Multistatus::new();
    document.push(response_of(&resource, &find.mode));
    if depth == Depth::One {
        for child in &resource.children {
            document.push(child_response(child, &find.mode));
        }
    }
    xml(StatusCode::MULTI_STATUS, document.render())
}

/// How deep a `PROPFIND` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// The resource alone.
    Zero,
    /// The resource and its children.
    One,
}

/// The `response` of the resource itself.
fn response_of(resource: &Resource, mode: &PropFindMode) -> Response {
    let href = resource.href.clone();
    Response::props(
        href,
        propstats(
            &resource.name,
            resource.node.as_ref(),
            resource.is_collection(),
            mode,
        ),
    )
}

/// The `response` of one child.
fn child_response(child: &layout::Child, mode: &PropFindMode) -> Response {
    Response::props(
        child.href.clone(),
        propstats(&child.name, child.node.as_ref(), child.collection, mode),
    )
}

/// The `propstat`s for one resource: the properties it answers under `200`, and the ones
/// it does not have under `404`.
fn propstats(
    name: &str,
    node: Option<&crate::items::NodeItem>,
    collection: bool,
    mode: &PropFindMode,
) -> Vec<PropStat> {
    let live = live_properties(name, node, collection);
    match mode {
        PropFindMode::AllProp => vec![PropStat::ok(
            live.into_iter().map(|(_, property)| property).collect(),
        )],
        PropFindMode::PropName => vec![PropStat::ok(
            live.into_iter()
                .map(|(name, _)| Property::empty(name))
                .collect(),
        )],
        PropFindMode::Prop(wanted) => {
            let mut found = Vec::new();
            let mut missing = Vec::new();
            for wanted in wanted {
                match live.iter().find(|(name, _)| name == wanted) {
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

/// Every live property of the resource, in a stable order.
fn live_properties(
    name: &str,
    node: Option<&crate::items::NodeItem>,
    collection: bool,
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
    // Locks arrive with files task 23; until then the server advertises no lock support
    // rather than claiming a method it answers with 501.
    properties.push((dav("supportedlock"), Property::empty(dav("supportedlock"))));
    properties.push((dav("lockdiscovery"), Property::empty(dav("lockdiscovery"))));
    properties
}

/// The `getetag` value of a node: the strong `ETag` `GET /nodes/{id}` returns.
fn etag(node: &crate::items::NodeItem) -> String {
    let version = u64::try_from(node.version).unwrap_or_default();
    ETag::strong(version)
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

/// The status of a problem that escaped into a raw route.
fn status_of(problem: &Problem) -> StatusCode {
    problem.status()
}
