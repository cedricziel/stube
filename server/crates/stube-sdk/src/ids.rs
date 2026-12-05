//! Global IDs: `stube:<module>:<type>:<uuid>`, where the UUID is version 7.
//!
//! Typed IDs ([`Id<K>`]) carry their module and type in the Rust type and are stored in
//! the database as bare `uuid` values. [`GlobalId`] is the untyped form used where any
//! module's objects may appear (authorization tuples, events, object resolution).

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use uuid::Uuid;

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
    /// The UUID is not a version 7 UUID.
    #[error("the uuid is not a version 7 uuid")]
    NotV7,
}

/// A typed global ID: a version 7 UUID whose module and type are fixed by `K`.
pub struct Id<K: IdKind>(Uuid, PhantomData<fn() -> K>);

impl<K: IdKind> Id<K> {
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
        write!(f, "stube:{}:{}:{}", K::MODULE, K::TYPE, self.0.hyphenated())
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
}
