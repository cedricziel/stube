//! Global IDs: `stube:<module>:<type>:<uuid>`, where the UUID is version 7.
//!
//! Typed IDs ([`Id<K>`]) carry their module and type in the Rust type and are stored in
//! the database as bare `uuid` values. [`GlobalId`] is the untyped form used where any
//! module's objects may appear (authorization tuples, events, object resolution).

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use std::sync::Mutex;

use uuid::{ContextV7, Timestamp, Uuid};

/// One counter for the whole process, so IDs within a millisecond stay ordered.
static CONTEXT: Mutex<ContextV7> = Mutex::new(ContextV7::new());

/// The module and type a typed [`Id`] belongs to. Declare kinds with [`id_kind!`].
pub trait IdKind {
    /// The `<module>` segment, e.g. `core`.
    const MODULE: &'static str;
    /// The `<type>` segment, e.g. `household`.
    const TYPE: &'static str;
}

/// Why a string or UUID is not a valid global ID.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum IdError {
    /// The string does not start with `stube:`.
    #[error("a global id must start with `stube:`")]
    Prefix,
    /// The string does not have exactly four `:`-separated segments.
    #[error("a global id has exactly four segments: `stube:<module>:<type>:<uuid>`")]
    Segments,
    /// The module segment is not 1 to 32 characters of `[a-z][a-z0-9-]*`.
    #[error("the module segment must match `[a-z][a-z0-9-]*` and be at most 32 characters")]
    Module,
    /// The type segment is not 1 to 32 characters of `[a-z][a-z0-9-]*`.
    #[error("the type segment must match `[a-z][a-z0-9-]*` and be at most 32 characters")]
    Type,
    /// The UUID segment is not a lowercase hyphenated UUID.
    #[error("the uuid segment must be a lowercase hyphenated uuid")]
    Uuid,
    /// The UUID is not a version 7 UUID.
    #[error("the uuid is not a version 7 uuid")]
    NotV7,
    /// The ID is well formed but names another module or type.
    #[error("expected `{expected}`, found `{found}`")]
    Mismatch {
        /// `stube:<module>:<type>` of the expected kind.
        expected: String,
        /// `stube:<module>:<type>` of the parsed ID.
        found: String,
    },
}

const PREFIX: &str = "stube";
const MAX_SEGMENT_LEN: usize = 32;

fn is_valid_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    matches!(bytes.first(), Some(b'a'..=b'z'))
        && bytes.len() <= MAX_SEGMENT_LEN
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn parse_uuid(segment: &str) -> Result<Uuid, IdError> {
    let uuid = Uuid::try_parse(segment).map_err(|_| IdError::Uuid)?;
    let mut buf = Uuid::encode_buffer();
    if uuid.hyphenated().encode_lower(&mut buf) != segment {
        return Err(IdError::Uuid);
    }
    if uuid.get_version_num() != 7 {
        return Err(IdError::NotV7);
    }
    Ok(uuid)
}

/// An untyped global ID of any module and type.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlobalId {
    module: Box<str>,
    ty: Box<str>,
    uuid: Uuid,
}

impl GlobalId {
    /// The `<module>` segment.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The `<type>` segment.
    #[must_use]
    pub fn type_name(&self) -> &str {
        &self.ty
    }

    /// The version 7 UUID.
    #[must_use]
    pub const fn uuid(&self) -> Uuid {
        self.uuid
    }

    fn is<K: IdKind>(&self) -> bool {
        &*self.module == K::MODULE && &*self.ty == K::TYPE
    }
}

impl std::str::FromStr for GlobalId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        let mut parts = s.split(':');
        if parts.next() != Some(PREFIX) {
            return Err(IdError::Prefix);
        }
        let (Some(module), Some(ty), Some(uuid), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(IdError::Segments);
        };
        if !is_valid_segment(module) {
            return Err(IdError::Module);
        }
        if !is_valid_segment(ty) {
            return Err(IdError::Type);
        }
        Ok(Self {
            module: module.into(),
            ty: ty.into(),
            uuid: parse_uuid(uuid)?,
        })
    }
}

impl fmt::Display for GlobalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{PREFIX}:{}:{}:{}",
            self.module,
            self.ty,
            self.uuid.hyphenated()
        )
    }
}

impl fmt::Debug for GlobalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<K: IdKind> From<Id<K>> for GlobalId {
    fn from(id: Id<K>) -> Self {
        Self {
            module: K::MODULE.into(),
            ty: K::TYPE.into(),
            uuid: id.0,
        }
    }
}

impl<K: IdKind> TryFrom<GlobalId> for Id<K> {
    type Error = IdError;

    fn try_from(id: GlobalId) -> Result<Self, IdError> {
        Self::try_from(&id)
    }
}

impl<K: IdKind> TryFrom<&GlobalId> for Id<K> {
    type Error = IdError;

    fn try_from(id: &GlobalId) -> Result<Self, IdError> {
        if id.is::<K>() {
            Self::from_uuid(id.uuid)
        } else {
            Err(IdError::Mismatch {
                expected: format!("{PREFIX}:{}:{}", K::MODULE, K::TYPE),
                found: format!("{PREFIX}:{}:{}", id.module, id.ty),
            })
        }
    }
}

impl<K: IdKind> std::str::FromStr for Id<K> {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        Self::try_from(&s.parse::<GlobalId>()?)
    }
}

/// A typed global ID: a version 7 UUID whose module and type are fixed by `K`.
pub struct Id<K: IdKind>(Uuid, PhantomData<fn() -> K>);

#[expect(
    clippy::new_without_default,
    reason = "a fresh ID is not a default value"
)]
impl<K: IdKind> Id<K> {
    /// Generates a new ID. IDs generated by one process sort in generation order,
    /// including IDs generated within the same millisecond.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v7(Timestamp::now(&CONTEXT)), PhantomData)
    }

    /// Wraps a UUID, such as one read from storage.
    ///
    /// # Errors
    ///
    /// Returns [`IdError::NotV7`] unless `uuid` is a version 7 UUID.
    pub fn from_uuid(uuid: Uuid) -> Result<Self, IdError> {
        if uuid.get_version_num() == 7 {
            Ok(Self(uuid, PhantomData))
        } else {
            Err(IdError::NotV7)
        }
    }

    /// The bare UUID, as stored in the database.
    #[must_use]
    pub const fn uuid(&self) -> Uuid {
        self.0
    }
}

impl<K: IdKind> Clone for Id<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: IdKind> Copy for Id<K> {}

impl<K: IdKind> PartialEq for Id<K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<K: IdKind> Eq for Id<K> {}

impl<K: IdKind> PartialOrd for Id<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<K: IdKind> Ord for Id<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl<K: IdKind> Hash for Id<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<K: IdKind> fmt::Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{PREFIX}:{}:{}:{}",
            K::MODULE,
            K::TYPE,
            self.0.hyphenated()
        )
    }
}

impl<K: IdKind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Declares an ID kind and its typed ID alias.
///
/// ```
/// stube_sdk::id_kind!(File, FileId, "files", "file");
/// ```
#[macro_export]
macro_rules! id_kind {
    ($kind:ident, $alias:ident, $module:literal, $ty:literal) => {
        #[doc = concat!("ID kind `stube:", $module, ":", $ty, "`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $kind {}

        impl $crate::ids::IdKind for $kind {
            const MODULE: &'static str = $module;
            const TYPE: &'static str = $ty;
        }

        #[doc = concat!("Typed global ID `stube:", $module, ":", $ty, ":<uuid>`.")]
        pub type $alias = $crate::ids::Id<$kind>;
    };
}

id_kind!(Household, HouseholdId, "core", "household");
id_kind!(Account, AccountId, "core", "account");
id_kind!(Session, SessionId, "core", "session");

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

    #[test]
    fn renders_canonical_lowercase_global_id() {
        let uuid = Uuid::parse_str(&UUID.to_uppercase()).unwrap();

        assert_eq!(
            HouseholdId::from_uuid(uuid).unwrap().to_string(),
            format!("stube:core:household:{UUID}")
        );
        assert_eq!(
            AccountId::from_uuid(uuid).unwrap().to_string(),
            format!("stube:core:account:{UUID}")
        );
        assert_eq!(
            SessionId::from_uuid(uuid).unwrap().to_string(),
            format!("stube:core:session:{UUID}")
        );
    }

    #[test]
    fn canonical_id_parses() {
        let id: GlobalId = format!("stube:files:file:{UUID}").parse().unwrap();

        assert_eq!(id.module(), "files");
        assert_eq!(id.type_name(), "file");
        assert_eq!(id.uuid(), Uuid::parse_str(UUID).unwrap());
        assert_eq!(id.to_string(), format!("stube:files:file:{UUID}"));
    }

    #[test]
    fn rejects_non_canonical_forms() {
        let long = "a".repeat(33);
        let cases = [
            (
                format!("stube:files:file:{}", UUID.to_uppercase()),
                IdError::Uuid,
            ),
            (format!("STUBE:files:file:{UUID}"), IdError::Prefix),
            (format!("urn:files:file:{UUID}"), IdError::Prefix),
            ("stube:files:file".to_owned(), IdError::Segments),
            (format!("stube:files:{UUID}"), IdError::Segments),
            (format!("stube:files:file:x:{UUID}"), IdError::Segments),
            (
                "stube:files:file:0193a4f2-7c1e-4b3a-9f00-4d2c1a7e5b10".to_owned(),
                IdError::NotV7,
            ),
            (
                "stube:files:file:0193a4f27c1e7b3a9f004d2c1a7e5b10".to_owned(),
                IdError::Uuid,
            ),
            ("stube:files:file:not-a-uuid".to_owned(), IdError::Uuid),
            (format!("stube:{long}:file:{UUID}"), IdError::Module),
            (format!("stube:files:{long}:{UUID}"), IdError::Type),
            (format!("stube:Files:file:{UUID}"), IdError::Module),
            (format!("stube:1files:file:{UUID}"), IdError::Module),
            (format!("stube:files::{UUID}"), IdError::Type),
            (format!("stube:files:fi_le:{UUID}"), IdError::Type),
        ];

        for (input, expected) in cases {
            assert_eq!(input.parse::<GlobalId>(), Err(expected.clone()), "{input}");
            assert_eq!(input.parse::<HouseholdId>(), Err(expected), "{input}");
        }
        assert!(
            format!("stube:{}:file:{UUID}", "a".repeat(32))
                .parse::<GlobalId>()
                .is_ok()
        );
    }

    #[test]
    fn ids_generated_in_a_burst_sort_in_generation_order() {
        let ids: Vec<HouseholdId> = (0..10_000).map(|_| HouseholdId::new()).collect();

        assert!(ids.windows(2).all(|w| w[0] < w[1]));
        assert!(ids.iter().all(|id| id.uuid().get_version_num() == 7));
    }

    #[test]
    fn typed_id_rejects_other_module_or_type() {
        for input in [
            format!("stube:files:file:{UUID}"),
            format!("stube:files:household:{UUID}"),
            format!("stube:core:account:{UUID}"),
        ] {
            let error = input.parse::<HouseholdId>().unwrap_err();
            assert!(matches!(error, IdError::Mismatch { .. }), "{input}");
            assert!(
                error
                    .to_string()
                    .contains("expected `stube:core:household`"),
                "{error}"
            );
        }

        let id: HouseholdId = format!("stube:core:household:{UUID}").parse().unwrap();
        assert_eq!(id.to_string(), format!("stube:core:household:{UUID}"));
        assert_eq!(HouseholdId::try_from(GlobalId::from(id)), Ok(id));
    }
}
