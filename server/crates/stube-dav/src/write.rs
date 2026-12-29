//! RFC 4918 response writers (files task 20.2, design D13): the `207 Multistatus` body
//! and the `DAV:error` body.

use http::StatusCode;
use quick_xml::escape::{escape, unescape};

use crate::DAV;
use crate::parse::PropName;

/// A `207 Multistatus` response.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Multistatus {
    responses: Vec<Response>,
}

impl Multistatus {
    /// An empty multistatus.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one response.
    pub fn push(&mut self, response: Response) {
        self.responses.push(response);
    }

    /// Whether no response was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.responses.is_empty()
    }

    /// The response elements.
    #[must_use]
    pub fn responses(&self) -> &[Response] {
        &self.responses
    }

    /// Serializes the `DAV:multistatus` document.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">",
        );
        for response in &self.responses {
            out.push_str("<D:response><D:href>");
            out.push_str(&escape(response.href.as_str()));
            out.push_str("</D:href>");
            for propstat in &response.propstats {
                out.push_str("<D:propstat><D:prop>");
                for property in &propstat.props {
                    property.write(&mut out);
                }
                out.push_str("</D:prop><D:status>");
                out.push_str(&status_line(propstat.status));
                out.push_str("</D:status>");
                if let Some(precondition) = propstat.error {
                    out.push_str("<D:error><D:");
                    out.push_str(&xml_tag(precondition));
                    out.push_str("/></D:error>");
                }
                out.push_str("</D:propstat>");
            }
            if let Some(status) = response.status {
                out.push_str("<D:status>");
                out.push_str(&status_line(status));
                out.push_str("</D:status>");
            }
            out.push_str("</D:response>");
        }
        out.push_str("</D:multistatus>");
        out
    }
}

/// One `response` of a multistatus: a href with either a status or propstats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The resource's href, escaped when written.
    pub href: String,
    /// A status for the whole resource, used instead of `propstats`.
    pub status: Option<StatusCode>,
    /// Per-property results.
    pub propstats: Vec<PropStat>,
}

impl Response {
    /// A response for `href` carrying `propstats`.
    #[must_use]
    pub fn props(href: impl Into<String>, propstats: Vec<PropStat>) -> Self {
        Self {
            href: href.into(),
            status: None,
            propstats,
        }
    }

    /// A response for `href` with one status and no properties.
    #[must_use]
    pub fn status(href: impl Into<String>, status: StatusCode) -> Self {
        Self {
            href: href.into(),
            status: Some(status),
            propstats: Vec::new(),
        }
    }
}

/// One `propstat`: properties that share a status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropStat {
    /// The status of these properties.
    pub status: StatusCode,
    /// The properties.
    pub props: Vec<Property>,
    /// The `DAV:` precondition that failed (RFC 4918, section 16).
    pub error: Option<&'static str>,
}

impl PropStat {
    /// The `200 OK` properties.
    #[must_use]
    pub fn ok(props: Vec<Property>) -> Self {
        Self {
            status: StatusCode::OK,
            props,
            error: None,
        }
    }

    /// Properties `href` could not return, e.g. `403 Forbidden`.
    #[must_use]
    pub fn failed(status: StatusCode, props: Vec<Property>) -> Self {
        Self {
            status,
            props,
            error: None,
        }
    }

    /// Names the `DAV:` precondition that failed, e.g. `cannot-modify-protected-property`.
    #[must_use]
    pub fn because(mut self, precondition: &'static str) -> Self {
        self.error = Some(precondition);
        self
    }
}

/// One property and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    /// The property name.
    pub name: PropName,
    /// The raw inner XML for a live property, or escaped text for a dead one; `None`
    /// writes an empty element.
    pub value: Option<String>,
}

impl Property {
    /// An empty property element, e.g. `resourcetype`.
    #[must_use]
    pub fn empty(name: PropName) -> Self {
        Self { name, value: None }
    }

    /// A property whose value is user text; the writer escapes it.
    #[must_use]
    pub fn text(name: PropName, value: impl Into<String>) -> Self {
        Self {
            name,
            value: Some(escape(value.into()).into_owned()),
        }
    }

    /// A property whose value is already XML, for live properties built by the server.
    #[must_use]
    pub fn xml(name: PropName, xml: impl Into<String>) -> Self {
        Self {
            name,
            value: Some(xml.into()),
        }
    }

    /// Writes the property element.
    fn write(&self, out: &mut String) {
        let (prefix, attributes) = if self.name.namespace == DAV {
            ("D:", String::new())
        } else if self.name.namespace.is_empty() {
            ("", String::new())
        } else {
            (
                "x:",
                format!(" xmlns:x=\"{}\"", escape(self.name.namespace.as_str())),
            )
        };
        let tag = format!("{prefix}{}", xml_tag(&self.name.name));
        out.push('<');
        out.push_str(&tag);
        out.push_str(&attributes);
        if let Some(value) = &self.value {
            out.push('>');
            out.push_str(value);
            out.push_str("</");
            out.push_str(&tag);
            out.push('>');
        } else {
            out.push_str("/>");
        }
    }
}

/// A local XML name, refused (replaced by `_`) when it is not a valid name.
fn xml_tag(name: &str) -> String {
    let valid = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if valid {
        name.to_owned()
    } else {
        "_".to_owned()
    }
}

/// `HTTP/1.1 200 OK` for a status code.
fn status_line(status: StatusCode) -> String {
    match status.canonical_reason() {
        Some(reason) => format!("HTTP/1.1 {} {reason}", status.as_u16()),
        None => format!("HTTP/1.1 {}", status.as_u16()),
    }
}

/// The `DAV:error` document for `precondition`, e.g. `propfind-finite-depth`.
///
/// # Errors
///
/// `None` when `precondition` is not a plain XML name of at most 64 ASCII characters,
/// which keeps a caller-supplied value out of the markup.
#[must_use]
pub fn error_body(precondition: &str) -> Option<String> {
    let valid = !precondition.is_empty()
        && precondition.len() <= 64
        && precondition
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && precondition
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    valid.then(|| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:error xmlns:D=\"DAV:\"><D:{precondition}/></D:error>"
        )
    })
}

/// Decodes an escaped XML value, for callers reading a stored dead property.
///
/// # Errors
///
/// `None` when the value holds an entity that is not predefined.
#[must_use]
pub fn unescape_text(value: &str) -> Option<String> {
    unescape(value).ok().map(std::borrow::Cow::into_owned)
}
