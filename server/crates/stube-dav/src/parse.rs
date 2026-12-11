//! Bounded RFC 4918 request parsing (files tasks 20.1, design D13).

use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::{Namespace, ResolveResult};

use crate::{DAV, MAX_XML_BYTES, MAX_XML_DEPTH};

/// A property by namespace URI and local name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PropName {
    /// The namespace URI; empty when the property is unqualified.
    pub namespace: String,
    /// The local name.
    pub name: String,
}

impl PropName {
    /// The property `name` in `namespace`.
    #[must_use]
    pub fn new(namespace: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            name: name.into(),
        }
    }

    /// A property of the DAV namespace.
    #[must_use]
    pub fn dav(name: impl Into<String>) -> Self {
        Self::new(DAV, name)
    }

    /// Whether this is a DAV property.
    #[must_use]
    pub fn is_dav(&self) -> bool {
        self.namespace == DAV
    }
}

/// What a `PROPFIND` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropFindMode {
    /// Every live and dead property.
    AllProp,
    /// The names of every property, without values.
    PropName,
    /// The listed properties.
    Prop(Vec<PropName>),
}

/// A parsed `PROPFIND` body; an empty body is `allprop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropFind {
    /// The requested mode.
    pub mode: PropFindMode,
}

/// One operation of a `PROPPATCH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropPatchOp {
    /// Set the property to this text value.
    Set {
        /// The property.
        name: PropName,
        /// Its new text value.
        value: PropertyValue,
    },
    /// Remove the property.
    Remove {
        /// The property.
        name: PropName,
    },
}

/// The text value of a dead property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyValue(pub String);

/// A parsed `PROPPATCH` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropPatch {
    /// The operations in document order.
    pub ops: Vec<PropPatchOp>,
}

/// Whether a `LOCK` is exclusive or shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockScope {
    /// Only the holder may write.
    Exclusive,
    /// Several holders may write.
    Shared,
}

/// A parsed `LOCK` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockRequest {
    /// The requested scope.
    pub scope: LockScope,
    /// The self-contained DAV owner element, including inherited namespace bindings.
    pub owner: Option<String>,
}

/// Why a `WebDAV` request body was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum XmlError {
    /// The body is larger than [`MAX_XML_BYTES`].
    #[error("the request body is larger than 1 MiB")]
    Oversized,
    /// The document nests deeper than [`MAX_XML_DEPTH`] elements.
    #[error("the request XML nests deeper than 32 elements")]
    TooDeep,
    /// The document carries a DTD, which could expand entities.
    #[error("a document type declaration is not allowed")]
    Doctype,
    /// The root element is not the document this method expects.
    #[error("expected a {0} document")]
    WrongRoot(&'static str),
    /// The document is not well-formed or a value is unsupported.
    #[error("malformed XML: {0}")]
    Malformed(String),
}

impl From<quick_xml::Error> for XmlError {
    fn from(error: quick_xml::Error) -> Self {
        Self::Malformed(error.to_string())
    }
}

/// A reader that refuses oversized, DTD-bearing and too deeply nested documents.
struct Guarded<'a> {
    reader: NsReader<&'a [u8]>,
    depth: usize,
}

impl<'a> Guarded<'a> {
    fn new(body: &'a [u8]) -> Result<Self, XmlError> {
        if body.len() > MAX_XML_BYTES {
            return Err(XmlError::Oversized);
        }
        let lower = body.to_ascii_lowercase();
        if lower.windows(9).any(|w| w == b"<!doctype") || lower.windows(8).any(|w| w == b"<!entity")
        {
            return Err(XmlError::Doctype);
        }
        let mut reader = NsReader::from_reader(body);
        reader.config_mut().trim_text(false);
        Ok(Self { reader, depth: 0 })
    }

    fn next(&mut self) -> Result<(ResolveResult<'_>, Event<'a>), XmlError> {
        let (ns, event) = self.reader.read_resolved_event()?;
        match event {
            Event::Start(_) => {
                self.depth += 1;
                if self.depth > MAX_XML_DEPTH {
                    return Err(XmlError::TooDeep);
                }
            }
            Event::End(_) => {
                self.depth = self.depth.saturating_sub(1);
            }
            _ => {}
        }
        Ok((ns, event))
    }
}

/// Whether a resolved name is in the DAV namespace.
fn is_dav(ns: &ResolveResult<'_>) -> bool {
    matches!(ns, ResolveResult::Bound(Namespace(uri)) if *uri == DAV)
}

/// The namespace URI of a resolved name; empty when unbound.
fn namespace_of(ns: &ResolveResult<'_>) -> String {
    match ns {
        ResolveResult::Bound(Namespace(uri)) => (*uri).to_owned(),
        _ => String::new(),
    }
}

/// Reads until the closing element of a subtree that is already open.
fn skip_element(reader: &mut Guarded<'_>) -> Result<(), XmlError> {
    let mut depth = 1_usize;
    loop {
        let (_, event) = reader.next()?;
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}

/// Reads the root element and checks its DAV local name.
fn expect_root(reader: &mut Guarded<'_>, root: &'static str) -> Result<(), XmlError> {
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Start(element) => {
                let matches = is_dav(&ns) && element.local_name().as_ref() == root;
                if !matches {
                    return Err(XmlError::WrongRoot(root));
                }
                return Ok(());
            }
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::Text(_) => {}
            Event::Eof => {
                return Err(XmlError::Malformed(
                    "the document has no root element".into(),
                ));
            }
            _ => return Err(XmlError::WrongRoot(root)),
        }
    }
}

/// Decodes one text event, resolving only the predefined entities.
fn text_of(event: &quick_xml::events::BytesText<'_>) -> Result<String, XmlError> {
    let decoded = event.xml10_content();
    let unescaped = quick_xml::escape::unescape(&decoded)
        .map_err(|error| XmlError::Malformed(error.to_string()))?;
    Ok(unescaped.into_owned())
}

/// Parses a `PROPFIND` body; an empty body asks for `allprop`.
///
/// # Errors
///
/// [`XmlError`] for an oversized or DTD-bearing document, too deep nesting, another
/// root element, or malformed XML.
pub fn parse_propfind(body: &[u8]) -> Result<PropFind, XmlError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(PropFind {
            mode: PropFindMode::AllProp,
        });
    }
    let mut reader = Guarded::new(body)?;
    expect_root(&mut reader, "propfind")?;
    let mut mode = None;
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Empty(element) if is_dav(&ns) => match element.local_name().as_ref() {
                "allprop" => mode = Some(PropFindMode::AllProp),
                "propname" => mode = Some(PropFindMode::PropName),
                _ => {}
            },
            Event::Start(element) if is_dav(&ns) => match element.local_name().as_ref() {
                "allprop" => {
                    skip_element(&mut reader)?;
                    mode = Some(PropFindMode::AllProp);
                }
                "propname" => {
                    skip_element(&mut reader)?;
                    mode = Some(PropFindMode::PropName);
                }
                "prop" => mode = Some(PropFindMode::Prop(prop_names(&mut reader)?)),
                _ => skip_element(&mut reader)?,
            },
            Event::End(element) if is_dav(&ns) && element.local_name().as_ref() == "propfind" => {
                break;
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
    end_of_document(&mut reader)?;
    Ok(PropFind {
        mode: mode.unwrap_or(PropFindMode::AllProp),
    })
}

/// Refuses anything but whitespace, comments and processing instructions after the root
/// element, so malformed trailing content cannot ride on a well-formed document.
fn end_of_document(reader: &mut Guarded<'_>) -> Result<(), XmlError> {
    loop {
        match reader.next()?.1 {
            Event::Eof => return Ok(()),
            Event::Text(text) if text.bytes().all(|byte| byte.is_ascii_whitespace()) => {}
            Event::Comment(_) | Event::PI(_) => {}
            _ => {
                return Err(XmlError::Malformed("content after the root element".into()));
            }
        }
    }
}

/// The names inside an open `prop` element.
fn prop_names(reader: &mut Guarded<'_>) -> Result<Vec<PropName>, XmlError> {
    let mut names = Vec::new();
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Empty(element) => names.push(PropName::new(
                namespace_of(&ns),
                element.local_name().as_ref().to_owned(),
            )),
            Event::Start(element) => {
                names.push(PropName::new(
                    namespace_of(&ns),
                    element.local_name().as_ref().to_owned(),
                ));
                skip_element(reader)?;
            }
            Event::End(element) if is_dav(&ns) && element.local_name().as_ref() == "prop" => {
                return Ok(names);
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}

/// Parses a `PROPPATCH` body.
///
/// # Errors
///
/// As [`parse_propfind`], plus [`XmlError::WrongRoot`] for another document.
pub fn parse_proppatch(body: &[u8]) -> Result<PropPatch, XmlError> {
    let mut reader = Guarded::new(body)?;
    expect_root(&mut reader, "propertyupdate")?;
    let mut ops = Vec::new();
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Start(element) if is_dav(&ns) => {
                let set = match element.local_name().as_ref() {
                    "set" => true,
                    "remove" => false,
                    _ => {
                        skip_element(&mut reader)?;
                        continue;
                    }
                };
                patch_operations(&mut reader, set, &mut ops)?;
            }
            Event::End(element)
                if is_dav(&ns) && element.local_name().as_ref() == "propertyupdate" =>
            {
                break;
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
    Ok(PropPatch { ops })
}

/// The operations inside an open `set` or `remove` element.
fn patch_operations(
    reader: &mut Guarded<'_>,
    set: bool,
    ops: &mut Vec<PropPatchOp>,
) -> Result<(), XmlError> {
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Start(element) if is_dav(&ns) && element.local_name().as_ref() == "prop" => {
                properties(reader, set, ops)?;
                return Ok(());
            }
            Event::Start(_) | Event::Empty(_) => skip_element(reader)?,
            Event::End(element)
                if is_dav(&ns) && matches!(element.local_name().as_ref(), "set" | "remove") =>
            {
                return Ok(());
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}

/// The properties inside an open `prop` element of a `PROPPATCH`.
fn properties(
    reader: &mut Guarded<'_>,
    set: bool,
    ops: &mut Vec<PropPatchOp>,
) -> Result<(), XmlError> {
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Empty(element) => {
                let name =
                    PropName::new(namespace_of(&ns), element.local_name().as_ref().to_owned());
                ops.push(if set {
                    PropPatchOp::Set {
                        name,
                        value: PropertyValue(String::new()),
                    }
                } else {
                    PropPatchOp::Remove { name }
                });
            }
            Event::Start(element) => {
                let name =
                    PropName::new(namespace_of(&ns), element.local_name().as_ref().to_owned());
                let value = element_text(reader)?;
                ops.push(if set {
                    PropPatchOp::Set {
                        name,
                        value: PropertyValue(value),
                    }
                } else {
                    PropPatchOp::Remove { name }
                });
            }
            Event::End(element) if is_dav(&ns) && element.local_name().as_ref() == "prop" => {
                return Ok(());
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}

/// The text of an open element, ignoring nested markup.
fn element_text(reader: &mut Guarded<'_>) -> Result<String, XmlError> {
    let mut text = String::new();
    let mut depth = 1_usize;
    loop {
        let (_, event) = reader.next()?;
        match event {
            Event::Text(value) => text.push_str(&text_of(&value)?),
            Event::CData(value) => text.push_str(&value.xml10_content()),
            Event::GeneralRef(reference) => {
                if let Some(character) = reference
                    .resolve_char_ref()
                    .map_err(|error| XmlError::Malformed(error.to_string()))?
                {
                    text.push(character);
                } else {
                    let name = reference.xml10_content().into_owned();
                    let resolved = quick_xml::escape::resolve_predefined_entity(&name)
                        .ok_or_else(|| XmlError::Malformed(format!("unknown entity `{name}`")))?;
                    text.push_str(resolved);
                }
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    return Ok(text.trim().to_owned());
                }
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}

/// Serializes a standalone owner fragment while retaining the parser's depth limit.
fn owner_xml(
    reader: &mut Guarded<'_>,
    element: quick_xml::events::BytesStart<'_>,
    empty: bool,
) -> Result<String, XmlError> {
    use quick_xml::name::PrefixDeclaration;

    let mut root = element.into_owned();
    for (prefix, namespace) in reader.reader.resolver().bindings() {
        let key = match prefix {
            PrefixDeclaration::Default => "xmlns".to_owned(),
            PrefixDeclaration::Named(name) => format!("xmlns:{name}"),
        };
        if root
            .try_get_attribute(key.as_str())
            .map_err(|e| XmlError::Malformed(e.to_string()))?
            .is_none()
        {
            root.push_attribute((key.as_str(), namespace.into_inner()));
        }
    }
    let depth = reader.depth;
    let mut writer = quick_xml::Writer::new(Vec::new());
    let mut emit = |event| {
        writer
            .write_event(event)
            .map_err(|e| XmlError::Malformed(e.to_string()))
    };
    if empty {
        emit(Event::Empty(root))?;
    } else {
        emit(Event::Start(root))?;
        while reader.depth >= depth {
            let (_, event) = reader.next()?;
            if matches!(event, Event::Eof | Event::DocType(_) | Event::Decl(_)) {
                return Err(XmlError::Malformed("invalid DAV owner".into()));
            }
            emit(event.into_owned())?;
        }
    }
    String::from_utf8(writer.into_inner()).map_err(|e| XmlError::Malformed(e.to_string()))
}

/// Parses a `LOCK` body (not a refresh, which has none).
///
/// # Errors
///
/// As [`parse_propfind`], plus [`XmlError::Malformed`] when the scope or owner is
/// missing.
pub fn parse_lock(body: &[u8]) -> Result<LockRequest, XmlError> {
    let mut reader = Guarded::new(body)?;
    expect_root(&mut reader, "lockinfo")?;
    let mut scope = None;
    let mut owner = None;
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Start(element) if is_dav(&ns) => match element.local_name().as_ref() {
                "lockscope" => scope = Some(lock_scope(&mut reader)?),
                "owner" => owner = Some(owner_xml(&mut reader, element, false)?),
                _ => skip_element(&mut reader)?,
            },
            Event::Empty(element) if is_dav(&ns) && element.local_name().as_ref() == "owner" => {
                owner = Some(owner_xml(&mut reader, element, true)?);
            }
            Event::End(element) if is_dav(&ns) && element.local_name().as_ref() == "lockinfo" => {
                break;
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
    Ok(LockRequest {
        scope: scope.ok_or_else(|| XmlError::Malformed("the lock has no lockscope".into()))?,
        owner: owner.filter(|value| !value.is_empty()),
    })
}

/// The scope inside an open `lockscope` element.
fn lock_scope(reader: &mut Guarded<'_>) -> Result<LockScope, XmlError> {
    loop {
        let (ns, event) = reader.next()?;
        match event {
            Event::Empty(element) if is_dav(&ns) => match element.local_name().as_ref() {
                "exclusive" => return Ok(LockScope::Exclusive),
                "shared" => return Ok(LockScope::Shared),
                _ => {}
            },
            Event::Start(element) if is_dav(&ns) => {
                let scope = match element.local_name().as_ref() {
                    "exclusive" => Some(LockScope::Exclusive),
                    "shared" => Some(LockScope::Shared),
                    _ => None,
                };
                skip_element(reader)?;
                if let Some(scope) = scope {
                    return Ok(scope);
                }
            }
            Event::End(element) if is_dav(&ns) && element.local_name().as_ref() == "lockscope" => {
                return Err(XmlError::Malformed("the lockscope is empty".into()));
            }
            Event::Eof => return Err(XmlError::Malformed("unexpected end of document".into())),
            _ => {}
        }
    }
}
