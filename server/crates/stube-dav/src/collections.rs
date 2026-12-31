//! What every module needs that shows its data to phones as collections of files: reading
//! a small `PROPFIND`, answering it for one resource, and saying why a change is refused.

use http::header::CONTENT_TYPE;
use http::{HeaderValue, StatusCode};

use crate::{
    Depth, Multistatus, PropFindMode, PropName, PropStat, Property, Response, parse_depth,
    parse_propfind,
};

/// The most properties that one `PROPFIND` may name.
const MAX_NAMES: usize = 32;
/// The most bytes in the name of a property together with its namespace.
const MAX_NAME_BYTES: usize = 256;

/// What a `PROPFIND` of a phone asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The properties.
    pub mode: PropFindMode,
    /// Whether also for what is inside the collection.
    pub deep: bool,
}

/// Reads a `PROPFIND` from its `Depth` header and its body.
///
/// # Errors
///
/// The status to answer: 400 for an unreadable header or body, 403 for an infinite depth and
/// 413 for more or longer names than a phone needs.
pub fn asked(depth: Option<&str>, body: &[u8]) -> Result<Asked, StatusCode> {
    let depth = parse_depth(depth).map_err(|_| StatusCode::BAD_REQUEST)?;
    if depth == Depth::Infinity {
        return Err(StatusCode::FORBIDDEN);
    }
    let mode = parse_propfind(body)
        .map_err(|_| StatusCode::BAD_REQUEST)?
        .mode;
    let long = |name: &PropName| name.namespace.len() + name.name.len() > MAX_NAME_BYTES;
    if matches!(&mode, PropFindMode::Prop(names) if names.len() > MAX_NAMES || names.iter().any(long))
    {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(Asked {
        mode,
        deep: depth == Depth::One,
    })
}

impl PropFindMode {
    /// Whether the request names this property. `allprop` names none, so a property that is
    /// costly to find out can be left out of it.
    #[must_use]
    pub fn asks(&self, name: &PropName) -> bool {
        matches!(self, Self::Prop(names) if names.contains(name))
    }
}

/// The name of the tag that changes with everything in a collection, so that a phone need not
/// list one that is as it was. A vendor extension that many clients read; the standard one is
/// RFC 6578.
#[must_use]
pub fn ctag_name() -> PropName {
    PropName::new("http://calendarserver.org/ns/", "getctag")
}

/// The properties of one file in a collection. `etag` is without quotes and is the opaque part
/// of a strong `ETag`.
#[must_use]
pub fn file(etag: &str, media_type: &str) -> Vec<Property> {
    vec![
        Property::empty(PropName::dav("resourcetype")),
        Property::text(PropName::dav("getetag"), format!("\"{etag}\"")),
        Property::text(PropName::dav("getcontenttype"), media_type),
    ]
}

impl Property {
    /// A property whose value is a link to `path`, a path that needs no escaping.
    #[must_use]
    pub fn href(name: PropName, path: &str) -> Self {
        Self::xml(name, format!("<D:href>{path}</D:href>"))
    }
}

impl Response {
    /// The answer for `href`, which has `props`: those that `mode` asks for, and a 404 for
    /// the names that the resource does not have.
    #[must_use]
    pub fn selected(href: &str, mut props: Vec<Property>, mode: &PropFindMode) -> Self {
        let mut absent = Vec::new();
        match mode {
            PropFindMode::AllProp => {}
            PropFindMode::PropName => props.iter_mut().for_each(|prop| prop.value = None),
            PropFindMode::Prop(names) => {
                let known = |name: &PropName| props.iter().any(|prop| prop.name == *name);
                absent.extend(names.iter().filter(|name| !known(name)).cloned());
                props.retain(|prop| names.contains(&prop.name));
            }
        }
        let mut stats = Vec::new();
        if !props.is_empty() || absent.is_empty() {
            stats.push(PropStat::ok(props));
        }
        if !absent.is_empty() {
            let absent = absent.into_iter().map(Property::empty).collect();
            stats.push(PropStat::failed(StatusCode::NOT_FOUND, absent));
        }
        Self::props(href, stats)
    }
}

impl Multistatus {
    /// The whole `207` answer.
    #[must_use]
    pub fn answer(&self) -> http::Response<String> {
        xml(StatusCode::MULTI_STATUS, self.render())
    }
}

/// The `403` that says why a change or a report is refused. `element` is XML in which `D:` is
/// the `DAV:` namespace and `C:` is `namespace`.
#[must_use]
pub fn refusal(namespace: &str, element: &str) -> http::Response<String> {
    xml(
        StatusCode::FORBIDDEN,
        format!(r#"<D:error xmlns:D="DAV:" xmlns:C="{namespace}">{element}</D:error>"#),
    )
}

fn xml(status: StatusCode, body: String) -> http::Response<String> {
    let mut answer = http::Response::new(body);
    *answer.status_mut() = status;
    let kind = HeaderValue::from_static("application/xml; charset=utf-8");
    answer.headers_mut().insert(CONTENT_TYPE, kind);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn propfind(names: &str) -> String {
        format!(r#"<D:propfind xmlns:D="DAV:"><D:prop>{names}</D:prop></D:propfind>"#)
    }

    #[test]
    fn a_propfind_is_read_within_its_limits() {
        let body = propfind("<D:getetag/>");
        let read = asked(Some("1"), body.as_bytes()).unwrap();
        assert!(read.deep);
        assert!(read.mode.asks(&PropName::dav("getetag")));
        assert!(!read.mode.asks(&ctag_name()));
        assert!(!asked(Some("0"), b"").unwrap().deep);

        let refused = |depth, body: &str| asked(depth, body.as_bytes()).unwrap_err();
        assert_eq!(refused(None, &body), StatusCode::FORBIDDEN);
        assert_eq!(refused(Some("2"), &body), StatusCode::BAD_REQUEST);
        assert_eq!(refused(Some("0"), "<D:propfind"), StatusCode::BAD_REQUEST);
        let many = propfind(&"<D:a/>".repeat(MAX_NAMES + 1));
        assert_eq!(refused(Some("0"), &many), StatusCode::PAYLOAD_TOO_LARGE);
        let long = propfind(&format!("<D:{}/>", "a".repeat(MAX_NAME_BYTES)));
        assert_eq!(refused(Some("0"), &long), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn a_resource_answers_what_is_asked() {
        let answer = |mode| Response::selected("/a.ics", file("1", "text/calendar"), &mode);
        let all = answer(PropFindMode::AllProp);
        assert_eq!(all.propstats, [PropStat::ok(file("1", "text/calendar"))]);

        let names = answer(PropFindMode::PropName);
        assert!(names.propstats[0].props.iter().all(|p| p.value.is_none()));

        let (etag, tag) = (PropName::dav("getetag"), ctag_name());
        let some = answer(PropFindMode::Prop(vec![etag.clone(), tag.clone()]));
        assert_eq!(
            some.propstats,
            [
                PropStat::ok(vec![Property::text(etag, "\"1\"")]),
                PropStat::failed(StatusCode::NOT_FOUND, vec![Property::empty(tag.clone())]),
            ]
        );
        // Without anything that is there, no empty 200.
        let none = answer(PropFindMode::Prop(vec![tag]));
        assert_eq!(none.propstats.len(), 1);
        assert_eq!(none.propstats[0].status, StatusCode::NOT_FOUND);
    }
}
