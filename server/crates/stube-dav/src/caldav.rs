//! The part of `CalDAV` (RFC 4791) that phones use to read a collection: what a calendar says
//! about itself, and the two reports that ask for its files.

use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::{Namespace, ResolveResult};

use crate::{DAV, PropFindMode, PropName, Property};

/// The `CalDAV` namespace URI.
pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";

/// The most files that one multiget may name.
const MAX_PATHS: usize = 200;
/// The most properties that one report may name.
const MAX_NAMES: usize = 16;
/// The most bytes in the name of a property together with its namespace.
const MAX_NAME_BYTES: usize = 256;

/// The addresses that every page and calendar of a module names, so that a phone finds its way.
#[derive(Debug, Clone, Copy)]
pub struct Home<'a> {
    /// The page about the caller.
    pub me: &'a str,
    /// The page that lists the calendars.
    pub calendars: &'a str,
}

impl Home<'_> {
    /// The properties of a page called `label`. `kind` is the XML of its `resourcetype`.
    #[must_use]
    pub fn page(self, label: &str, kind: &str) -> Vec<Property> {
        vec![
            Property::xml(PropName::dav("resourcetype"), kind),
            Property::text(PropName::dav("displayname"), label),
            Property::href(PropName::dav("current-user-principal"), self.me),
            Property::href(PropName::dav("principal-URL"), self.me),
            Property::href(PropName::new(CALDAV, "calendar-home-set"), self.calendars),
        ]
    }

    /// The properties of a calendar called `label`, whose files are at most `max_bytes` long
    /// and hold one kind of `component`, such as `VEVENT`.
    #[must_use]
    pub fn calendar(self, label: &str, component: &str, max_bytes: usize) -> Vec<Property> {
        let kind = format!(r#"<D:collection/><C:calendar xmlns:C="{CALDAV}"/>"#);
        let mut props = self.page(label, &kind);
        let reports = ["calendar-query", "calendar-multiget"].map(|name| {
            format!(
                r#"<D:supported-report><D:report><C:{name} xmlns:C="{CALDAV}"/></D:report></D:supported-report>"#
            )
        });
        props.extend([
            Property::xml(PropName::dav("supported-report-set"), reports.concat()),
            Property::xml(
                PropName::new(CALDAV, "supported-calendar-component-set"),
                format!(r#"<C:comp xmlns:C="{CALDAV}" name="{component}"/>"#),
            ),
            Property::text(
                PropName::new(CALDAV, "max-resource-size"),
                max_bytes.to_string(),
            ),
        ]);
        props
    }
}

/// The property that holds the text of a file.
#[must_use]
pub fn data_name() -> PropName {
    PropName::new(CALDAV, "calendar-data")
}

/// The text of a file, with its line ends as they are.
#[must_use]
pub fn data(text: &str) -> Property {
    let mut data = Property::text(data_name(), text);
    // XML normalizes physical CRLF. Keep CR as a character reference.
    data.value = data.value.map(|text| text.replace('\r', "&#13;"));
    data
}

/// What a report asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The properties, always [`PropFindMode::Prop`].
    pub mode: PropFindMode,
    /// The paths in a multiget, as sent. `None` for a query.
    pub paths: Option<Vec<String>>,
    /// The time range of a query, as sent.
    pub range: Option<TimeRange>,
}

/// The limits of a `time-range`, not checked in any way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    /// Its `start`.
    pub start: Option<String>,
    /// Its `end`.
    pub end: Option<String>,
}

/// Why a report is not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It is malformed or larger than a phone needs.
    Unreadable,
    /// It sets a condition that is not supported. RFC 4791, section 7.8: say so instead of
    /// answering another question.
    Filter,
}

impl Refused {
    /// The element that names an unsupported condition, for [`refusal`](crate::refusal).
    pub const FILTER: &str = "<C:supported-filter/>";
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Query,
    Multi,
    Props,
    Field,
    Href,
    Filter,
    Calendar,
    Component,
    Range,
}

/// Reads a `calendar-multiget`, or a `calendar-query` for every `component` or for those in a
/// time range.
///
/// # Errors
///
/// [`Refused`] for any other report.
pub fn parse_report(body: &[u8], component: &str) -> Result<Report, Refused> {
    use Refused::{Filter, Unreadable};
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = Vec::new();
    let (mut started, mut prop, mut filter) = (false, false, false);
    let (mut calendar, mut inside, mut range) = (false, false, None);
    let (mut names, mut paths, mut href) = (Vec::new(), Vec::new(), String::new());
    loop {
        let (namespace, event) = reader.read_resolved_event().map_err(|_| Unreadable)?;
        match event {
            Event::Start(element) => {
                let ResolveResult::Bound(Namespace(uri)) = namespace else {
                    return Err(Unreadable);
                };
                let local = element.local_name();
                let name = local.as_ref();
                let node = match (stack.last(), uri, name) {
                    (None, CALDAV, "calendar-query") if !started => Node::Query,
                    (None, CALDAV, "calendar-multiget") if !started => Node::Multi,
                    (Some(Node::Query | Node::Multi), DAV, "prop") if !prop => {
                        prop = true;
                        Node::Props
                    }
                    (Some(Node::Props), _, _)
                        if names.len() < MAX_NAMES && name.len() + uri.len() <= MAX_NAME_BYTES =>
                    {
                        names.push(PropName::new(uri, name));
                        Node::Field
                    }
                    (Some(Node::Multi), DAV, "href") if paths.len() < MAX_PATHS => Node::Href,
                    (Some(Node::Query), CALDAV, "filter") if !filter => {
                        filter = true;
                        Node::Filter
                    }
                    (Some(Node::Filter), CALDAV, "comp-filter") if !calendar => {
                        calendar = true;
                        Node::Calendar
                    }
                    (Some(Node::Calendar), CALDAV, "comp-filter") if !inside => {
                        inside = true;
                        Node::Component
                    }
                    (Some(Node::Component), CALDAV, "time-range") if range.is_none() => Node::Range,
                    (Some(Node::Filter | Node::Calendar | Node::Component | Node::Range), _, _) => {
                        return Err(Filter);
                    }
                    _ => return Err(Unreadable),
                };
                let attribute = |name| {
                    let value = element.try_get_attribute(name).map_err(|_| Unreadable)?;
                    Ok(value.map(|value| value.value.as_ref().to_owned()))
                };
                match node {
                    Node::Calendar if attribute("name")?.as_deref() != Some("VCALENDAR") => {
                        return Err(Filter);
                    }
                    Node::Component if attribute("name")?.as_deref() != Some(component) => {
                        return Err(Filter);
                    }
                    Node::Range => {
                        range = Some(TimeRange {
                            start: attribute("start")?,
                            end: attribute("end")?,
                        });
                    }
                    _ => {}
                }
                started = true;
                stack.push(node);
            }
            Event::End(_) => {
                if stack.pop().ok_or(Unreadable)? == Node::Href {
                    paths.push(std::mem::take(&mut href));
                }
            }
            Event::Text(text) if stack.last() == Some(&Node::Href) => {
                href.push_str(&text.xml10_content());
            }
            Event::Text(text) if text.xml10_content().trim().is_empty() => {}
            Event::Decl(_) if !started => {}
            Event::Comment(_) => {}
            Event::Eof
                if stack.is_empty() && !names.is_empty() && (calendar || !paths.is_empty()) =>
            {
                return Ok(Report {
                    mode: PropFindMode::Prop(names),
                    paths: (!calendar).then_some(paths),
                    range,
                });
            }
            _ => return Err(Unreadable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(root: &str, inside: &str) -> Result<Report, Refused> {
        let body = format!(
            r#"<C:{root} xmlns:D="DAV:" xmlns:C="{CALDAV}"><D:prop><D:getetag/></D:prop>{inside}</C:{root}>"#
        );
        parse_report(body.as_bytes(), "VTODO")
    }

    fn query(component: &str, condition: &str) -> Result<Report, Refused> {
        let filter = format!(
            r#"<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="{component}">{condition}</C:comp-filter></C:comp-filter></C:filter>"#
        );
        read("calendar-query", &filter)
    }

    #[test]
    fn a_multiget_names_its_files() {
        let two = "<D:href>/a/1.ics</D:href><D:href>/a/2.ics</D:href>";
        let report = read("calendar-multiget", two).unwrap();
        assert!(report.mode.asks(&PropName::dav("getetag")));
        assert_eq!(report.paths.unwrap(), ["/a/1.ics", "/a/2.ics"]);

        let most = "<D:href>/a</D:href>".repeat(MAX_PATHS);
        assert!(read("calendar-multiget", &most).is_ok());
        let more = format!("{most}<D:href>/a</D:href>");
        assert_eq!(read("calendar-multiget", &more), Err(Refused::Unreadable));
        assert_eq!(read("calendar-multiget", ""), Err(Refused::Unreadable));
    }

    #[test]
    fn a_query_asks_for_one_component_and_a_time() {
        let all = query("VTODO", "").unwrap();
        assert_eq!((all.paths, all.range), (None, None));
        let some = query("VTODO", r#"<C:time-range start="20260101T000000Z"/>"#).unwrap();
        let start = Some("20260101T000000Z".to_owned());
        assert_eq!(some.range, Some(TimeRange { start, end: None }));
    }

    #[test]
    fn a_condition_that_is_not_supported_is_named() {
        assert_eq!(query("VEVENT", ""), Err(Refused::Filter));
        let titled = r#"<C:prop-filter name="SUMMARY"/>"#;
        assert_eq!(query("VTODO", titled), Err(Refused::Filter));
        let twice = r#"<C:time-range start="1"/><C:time-range start="2"/>"#;
        assert_eq!(query("VTODO", twice), Err(Refused::Filter));
        // A query without a condition is malformed.
        assert_eq!(read("calendar-query", ""), Err(Refused::Unreadable));
    }

    #[test]
    fn a_report_cannot_define_entities() {
        let body = format!(
            r#"<!DOCTYPE x [<!ENTITY a "/a/1.ics">]><C:calendar-multiget xmlns:D="DAV:" xmlns:C="{CALDAV}"><D:prop><D:getetag/></D:prop><D:href>&a;</D:href></C:calendar-multiget>"#
        );
        let refused = parse_report(body.as_bytes(), "VEVENT");
        assert_eq!(refused, Err(Refused::Unreadable));
    }

    #[test]
    fn the_text_of_a_file_keeps_its_line_ends() {
        let value = data("A<B\r\n").value.unwrap();
        assert_eq!(value, "A&lt;B&#13;\n");
    }
}
