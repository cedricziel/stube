//! Parsers for the `WebDAV` request headers used by Files (RFC 4918).

use std::time::Duration;

use http::Uri;

/// A malformed `WebDAV` header or a destination outside the request host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HeaderError {
    /// The field does not match the grammar for its header.
    #[error("invalid {0} header")]
    Invalid(
        /// The header field name.
        &'static str,
    ),
    /// A `Destination` header names another authority.
    #[error("Destination names another host")]
    ForeignHost,
}

/// Requested `WebDAV` traversal depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// The resource itself.
    Zero,
    /// The resource and its immediate children.
    One,
    /// The resource and all descendants.
    Infinity,
}

/// Parses `Depth`; an absent value has the RFC default of `infinity`.
///
/// # Errors
///
/// Returns [`HeaderError::Invalid`] when the value is not `0`, `1` or `infinity`.
pub fn parse_depth(value: Option<&str>) -> Result<Depth, HeaderError> {
    match value.map_or("infinity", str::trim) {
        "0" => Ok(Depth::Zero),
        "1" => Ok(Depth::One),
        value if value.eq_ignore_ascii_case("infinity") => Ok(Depth::Infinity),
        _ => Err(HeaderError::Invalid("Depth")),
    }
}

/// Whether COPY or MOVE may replace an existing destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overwrite {
    /// Replace an existing resource.
    Yes,
    /// Preserve an existing resource and return precondition failed.
    No,
}

/// Parses `Overwrite`; an absent value defaults to `T`.
///
/// # Errors
///
/// Returns [`HeaderError::Invalid`] when the value is neither `T` nor `F`.
pub fn parse_overwrite(value: Option<&str>) -> Result<Overwrite, HeaderError> {
    match value.map_or("T", str::trim) {
        value if value.eq_ignore_ascii_case("T") => Ok(Overwrite::Yes),
        value if value.eq_ignore_ascii_case("F") => Ok(Overwrite::No),
        _ => Err(HeaderError::Invalid("Overwrite")),
    }
}

/// A validated absolute `Destination` URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination(
    /// The absolute URI supplied by the client.
    pub Uri,
);

/// Parses an absolute `Destination` URI and rejects another host or port.
///
/// # Errors
///
/// Returns [`HeaderError::Invalid`] for a malformed URI or a path outside the Files
/// DAV root, and [`HeaderError::ForeignHost`] when its authority differs from the
/// request origin.
pub fn parse_destination(value: &str, request_origin: &Uri) -> Result<Destination, HeaderError> {
    let destination: Uri = value
        .trim()
        .parse()
        .map_err(|_| HeaderError::Invalid("Destination"))?;
    let destination_authority = destination
        .authority()
        .ok_or(HeaderError::Invalid("Destination"))?;
    let request_authority = request_origin
        .authority()
        .ok_or(HeaderError::Invalid("request origin"))?;
    let default_port = match request_origin.scheme_str() {
        Some("http") => 80,
        Some("https") => 443,
        _ => return Err(HeaderError::ForeignHost),
    };
    let effective_port = |authority: &http::uri::Authority| {
        if authority.as_str() == authority.host() {
            Ok(default_port)
        } else {
            authority.port_u16().ok_or(HeaderError::ForeignHost)
        }
    };
    if destination.scheme() != request_origin.scheme()
        || destination_authority.as_str().contains('@')
        || request_authority.as_str().contains('@')
        || !destination_authority
            .host()
            .eq_ignore_ascii_case(request_authority.host())
        || effective_port(destination_authority)? != effective_port(request_authority)?
    {
        return Err(HeaderError::ForeignHost);
    }
    if !destination.path().starts_with("/dav/files/") || destination.query().is_some() {
        return Err(HeaderError::Invalid("Destination"));
    }
    Ok(Destination(destination))
}

/// One state token or entity tag in a `WebDAV` `If` condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IfTerm {
    /// A lock token or other state URI, without angle brackets.
    StateToken(String),
    /// An entity tag, including its quotes and optional `W/` prefix.
    EntityTag(String),
}

/// A condition inside one parenthesized `If` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfCondition {
    /// Whether `Not` precedes the condition.
    pub negated: bool,
    /// The state token or entity tag being tested.
    pub term: IfTerm,
}

/// Conditions in parentheses are `ORed` with other lists for the same resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfList(
    /// Conditions which are `ANDed` within this list.
    pub Vec<IfCondition>,
);

/// One resource tag and its alternative condition lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedIfList {
    /// The resource URI from the tag, without angle brackets.
    pub resource: String,
    /// Alternative condition lists for this resource.
    pub lists: Vec<IfList>,
}

/// Parsed tagged or untagged RFC 4918 `If` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IfHeader {
    /// Lists apply to the request URI.
    Untagged(Vec<IfList>),
    /// Each resource tag scopes its following lists.
    Tagged(Vec<TaggedIfList>),
}

/// Parses the RFC 4918 `If` header grammar.
///
/// # Errors
///
/// Returns [`HeaderError::Invalid`] when the header is empty or does not match the
/// RFC 4918 grammar.
pub fn parse_if(value: &str) -> Result<IfHeader, HeaderError> {
    let mut parser = IfParser::new(value);
    parser.whitespace();
    let result = if parser.peek() == Some(b'(') {
        let mut lists = Vec::new();
        while parser.peek() == Some(b'(') {
            lists.push(parser.list()?);
            parser.whitespace();
        }
        IfHeader::Untagged(lists)
    } else {
        let mut tagged = Vec::new();
        while parser.peek() == Some(b'<') {
            let resource = parser.angle("If")?;
            parser.whitespace();
            let mut lists = Vec::new();
            while parser.peek() == Some(b'(') {
                lists.push(parser.list()?);
                parser.whitespace();
            }
            if lists.is_empty() {
                return Err(HeaderError::Invalid("If"));
            }
            tagged.push(TaggedIfList { resource, lists });
        }
        IfHeader::Tagged(tagged)
    };
    if parser.peek().is_some() {
        return Err(HeaderError::Invalid("If"));
    }
    match &result {
        IfHeader::Untagged(lists) if lists.is_empty() => Err(HeaderError::Invalid("If")),
        IfHeader::Tagged(tags) if tags.is_empty() => Err(HeaderError::Invalid("If")),
        _ => Ok(result),
    }
}

struct IfParser<'a> {
    input: &'a str,
    offset: usize,
}

impl<'a> IfParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, offset: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.offset).copied()
    }

    fn whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.offset += 1;
        }
    }

    fn angle(&mut self, header: &'static str) -> Result<String, HeaderError> {
        if self.peek() != Some(b'<') {
            return Err(HeaderError::Invalid(header));
        }
        let start = self.offset + 1;
        self.offset = start;
        while let Some(byte) = self.peek() {
            if byte == b'>' {
                if self.offset == start {
                    return Err(HeaderError::Invalid(header));
                }
                let value = self.input[start..self.offset].to_owned();
                self.offset += 1;
                return Ok(value);
            }
            if byte.is_ascii_control() || byte == b'<' {
                return Err(HeaderError::Invalid(header));
            }
            self.offset += 1;
        }
        Err(HeaderError::Invalid(header))
    }

    fn list(&mut self) -> Result<IfList, HeaderError> {
        if self.peek() != Some(b'(') {
            return Err(HeaderError::Invalid("If"));
        }
        self.offset += 1;
        let mut conditions = Vec::new();
        loop {
            self.whitespace();
            if self.peek() == Some(b')') {
                self.offset += 1;
                break;
            }
            if self.peek().is_none() {
                return Err(HeaderError::Invalid("If"));
            }
            let negated = self.negation();
            let term = match self.peek() {
                Some(b'<') => IfTerm::StateToken(self.angle("If")?),
                Some(b'[') => IfTerm::EntityTag(self.entity_tag()?),
                _ => return Err(HeaderError::Invalid("If")),
            };
            conditions.push(IfCondition { negated, term });
        }
        if conditions.is_empty() {
            return Err(HeaderError::Invalid("If"));
        }
        Ok(IfList(conditions))
    }

    fn negation(&mut self) -> bool {
        let rest = &self.input.as_bytes()[self.offset..];
        if rest.len() >= 4
            && rest[..3].eq_ignore_ascii_case(b"Not")
            && matches!(rest[3], b' ' | b'\t')
        {
            self.offset += 3;
            self.whitespace();
            true
        } else {
            false
        }
    }

    fn entity_tag(&mut self) -> Result<String, HeaderError> {
        if self.peek() != Some(b'[') {
            return Err(HeaderError::Invalid("If"));
        }
        self.offset += 1;
        let start = self.offset;
        while let Some(byte) = self.peek() {
            if byte == b']' {
                let value = &self.input[start..self.offset];
                if !valid_entity_tag(value) {
                    return Err(HeaderError::Invalid("If"));
                }
                self.offset += 1;
                return Ok(value.to_owned());
            }
            self.offset += 1;
        }
        Err(HeaderError::Invalid("If"))
    }
}

fn valid_entity_tag(value: &str) -> bool {
    let opaque = value.strip_prefix("W/").unwrap_or(value);
    opaque.len() >= 2
        && opaque.starts_with('"')
        && opaque.ends_with('"')
        && opaque[1..opaque.len() - 1]
            .bytes()
            .all(|byte| byte == 0x21 || (0x23..=0x7e).contains(&byte) || byte >= 0x80)
}

/// A lock timeout in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeout(u32);

impl Timeout {
    /// The requested duration in seconds.
    #[must_use]
    pub const fn as_secs(self) -> u32 {
        self.0
    }

    /// The requested duration as a standard library value.
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_secs(self.0 as u64)
    }
}

/// Parses timeout alternatives; defaults to 600 seconds and caps at 3600.
///
/// # Errors
///
/// Returns [`HeaderError::Invalid`] when an alternative is not `Infinite` or
/// `Second-<digits>`.
pub fn parse_timeout(value: Option<&str>) -> Result<Timeout, HeaderError> {
    let Some(value) = value else {
        return Ok(Timeout(600));
    };
    let mut selected = None;
    for alternative in value.split(',') {
        let alternative = alternative.trim();
        let seconds = if alternative.eq_ignore_ascii_case("Infinite") {
            3600
        } else if alternative
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Second-"))
        {
            let digits = alternative
                .get(7..)
                .ok_or(HeaderError::Invalid("Timeout"))?;
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(HeaderError::Invalid("Timeout"));
            }
            digits.bytes().fold(0_u32, |value, byte| {
                value
                    .saturating_mul(10)
                    .saturating_add(u32::from(byte - b'0'))
                    .min(3600)
            })
        } else {
            return Err(HeaderError::Invalid("Timeout"));
        };
        selected.get_or_insert(seconds);
    }
    selected
        .map(|seconds| Timeout(seconds.min(3600)))
        .ok_or(HeaderError::Invalid("Timeout"))
}
