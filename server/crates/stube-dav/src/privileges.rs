//! What a person may do in a collection (RFC 3744), for phones that ask before they write.

use crate::{PropName, Property};

/// A change that needs the right to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Write {
    /// Changing what is there.
    Content,
    /// Adding to the collection.
    Bind,
    /// Deleting from the collection.
    Unbind,
}

impl Write {
    const fn name(self) -> &'static str {
        match self {
            Self::Content => "write-content",
            Self::Bind => "bind",
            Self::Unbind => "unbind",
        }
    }
}

/// `current-user-privilege-set` of a collection that the person can see and, with `writes`,
/// also change.
#[must_use]
pub fn privileges(writes: bool) -> Property {
    let read = ["read", "read-current-user-privilege-set"];
    // Some phones take `write-properties` alone for the right to change what is inside.
    let write: &[_] = if writes {
        &["write-content", "write-properties", "bind", "unbind"]
    } else {
        &[]
    };
    let held = read.iter().chain(write);
    let held = held.map(|name| format!("<D:privilege><D:{name}/></D:privilege>"));
    Property::xml(
        PropName::dav("current-user-privilege-set"),
        held.collect::<String>(),
    )
}

/// The element that says which right is missing at `href` (section 7.1.1). `href` is a path that
/// needs no escaping.
#[must_use]
pub fn need_privileges(write: Write, href: &str) -> String {
    let name = write.name();
    format!(
        "<D:need-privileges><D:resource><D:href>{href}</D:href>\
         <D:privilege><D:{name}/></D:privilege></D:resource></D:need-privileges>"
    )
}
