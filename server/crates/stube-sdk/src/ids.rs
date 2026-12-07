//! Global IDs: `stube:<module>:<type>:<uuid>`, where the UUID is version 7. Event IDs
//! also permit version 5 for deterministic synthetic snapshot events.
//!
//! Typed IDs ([`Id<K>`]) carry their module and type in the Rust type and are stored in
//! the database as bare `uuid` values. [`GlobalId`] is the untyped form used where any
//! module's objects may appear (authorization tuples, events, object resolution).

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use uuid::Uuid;

/// The module and type a typed [`Id`] belongs to. Both must match `[a-z][a-z0-9-]*` (at
/// most 32 characters); using an `Id` of a kind that does not fails to compile. Declare
/// kinds with [`id_kind!`](crate::id_kind!).
///
/// ```compile_fail
/// enum Photo {}
/// impl stube_sdk::IdKind for Photo {
///     const MODULE: &'static str = "Photos";
///     const TYPE: &'static str = "photo";
/// }
/// let _ = stube_sdk::Id::<Photo>::new();
/// ```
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
    /// The UUID is not an RFC 9562 version 7 UUID.
    #[error("the uuid is not a version 7 uuid")]
    NotV7,
    /// A subject's `#relation` suffix does not match `[a-z][a-z0-9_]*`.
    #[error("the relation after `#` must match `[a-z][a-z0-9_]*`")]
    Relation,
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

/// Whether `segment` matches `[a-z][a-z0-9-]*` with at most 32 characters.
/// Used by [`id_kind!`](crate::id_kind!) to reject invalid kinds at compile time.
#[doc(hidden)]
#[must_use]
pub const fn is_valid_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_SEGMENT_LEN || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() {
        if !matches!(bytes[i], b'a'..=b'z' | b'0'..=b'9' | b'-') {
            return false;
        }
        i += 1;
    }
    true
}

fn require_v7(uuid: Uuid) -> Result<Uuid, IdError> {
    if uuid.get_version() == Some(uuid::Version::SortRand)
        && uuid.get_variant() == uuid::Variant::RFC4122
    {
        Ok(uuid)
    } else {
        Err(IdError::NotV7)
    }
}

/// Splits a canonical global ID into module, type and version 7 UUID.
fn parse_parts(s: &str) -> Result<(&str, &str, Uuid), IdError> {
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
    // 36 characters is only the hyphenated form; uppercase hex is not canonical.
    if uuid.len() != 36 || uuid.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(IdError::Uuid);
    }
    let uuid = Uuid::try_parse(uuid).map_err(|_| IdError::Uuid)?;
    Ok((module, ty, require_v7(uuid)?))
}

/// Fails compilation wherever an `Id<K>` is created or rendered if `K` was implemented
/// by hand with a non-canonical module or type.
const fn assert_kind<K: IdKind>() {
    const {
        assert!(
            is_valid_segment(K::MODULE) && is_valid_segment(K::TYPE),
            "IdKind: module and type must match `[a-z][a-z0-9-]*`, at most 32 characters"
        );
    }
}

fn write_id(f: &mut fmt::Formatter<'_>, module: &str, ty: &str, uuid: Uuid) -> fmt::Result {
    write!(f, "{PREFIX}:{module}:{ty}:{}", uuid.hyphenated())
}

fn mismatch<K: IdKind>(module: &str, ty: &str) -> IdError {
    IdError::Mismatch {
        expected: format!("{PREFIX}:{}:{}", K::MODULE, K::TYPE),
        found: format!("{PREFIX}:{module}:{ty}"),
    }
}

/// An untyped global ID of any module and type.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlobalId {
    module: Box<str>,
    ty: Box<str>,
    uuid: Uuid,
}

impl GlobalId {
    /// The global ID of `uuid` in module `module` and type `ty`.
    ///
    /// # Errors
    ///
    /// [`IdError`] when a segment does not match `[a-z][a-z0-9-]*` (at most 32
    /// characters) or the UUID is not version 7.
    pub fn from_parts(module: &str, ty: &str, uuid: Uuid) -> Result<Self, IdError> {
        if !is_valid_segment(module) {
            return Err(IdError::Module);
        }
        if !is_valid_segment(ty) {
            return Err(IdError::Type);
        }
        Ok(Self {
            module: module.into(),
            ty: ty.into(),
            uuid: require_v7(uuid)?,
        })
    }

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
}

impl std::str::FromStr for GlobalId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        let (module, ty, uuid) = parse_parts(s)?;
        Ok(Self {
            module: module.into(),
            ty: ty.into(),
            uuid,
        })
    }
}

impl fmt::Display for GlobalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_id(f, &self.module, &self.ty, self.uuid)
    }
}

impl fmt::Debug for GlobalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<K: IdKind> From<Id<K>> for GlobalId {
    fn from(id: Id<K>) -> Self {
        assert_kind::<K>();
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
        if *id.module == *K::MODULE && *id.ty == *K::TYPE {
            // A `GlobalId` always holds a version 7 UUID.
            Ok(Self(id.uuid, PhantomData))
        } else {
            Err(mismatch::<K>(&id.module, &id.ty))
        }
    }
}

impl<K: IdKind> std::str::FromStr for Id<K> {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        let (module, ty, uuid) = parse_parts(s)?;
        if module == K::MODULE && ty == K::TYPE {
            Ok(Self(uuid, PhantomData))
        } else {
            Err(mismatch::<K>(module, ty))
        }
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
    /// including IDs generated within the same millisecond: `Uuid::now_v7` draws from
    /// one process-wide `ContextV7`.
    #[must_use]
    pub fn new() -> Self {
        assert_kind::<K>();
        Self(Uuid::now_v7(), PhantomData)
    }

    /// Wraps a UUID, such as one read from storage.
    ///
    /// # Errors
    ///
    /// Returns [`IdError::NotV7`] unless `uuid` is a version 7 UUID.
    pub fn from_uuid(uuid: Uuid) -> Result<Self, IdError> {
        assert_kind::<K>();
        let deterministic_event_id = K::MODULE == "core"
            && K::TYPE == "event"
            && uuid.get_version() == Some(uuid::Version::Sha1);
        let uuid = if deterministic_event_id {
            uuid
        } else {
            require_v7(uuid)?
        };
        Ok(Self(uuid, PhantomData))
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
        assert_kind::<K>();
        write_id(f, K::MODULE, K::TYPE, self.0)
    }
}

impl<K: IdKind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Declares an ID kind. Module and type must match `[a-z][a-z0-9-]*` (at most 32
/// characters); anything else fails to compile.
///
/// ```
/// stube_sdk::id_kind!(File, "files", "file");
/// pub type FileId = stube_sdk::Id<File>;
/// ```
///
/// ```compile_fail
/// stube_sdk::id_kind!(Bad, "Files", "file");
/// ```
#[macro_export]
macro_rules! id_kind {
    ($kind:ident, $module:literal, $ty:literal) => {
        #[doc = concat!("ID kind `stube:", $module, ":", $ty, "`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $kind {}

        impl $crate::ids::IdKind for $kind {
            const MODULE: &'static str = $module;
            const TYPE: &'static str = $ty;
        }

        const _: () = assert!(
            $crate::ids::is_valid_segment($module) && $crate::ids::is_valid_segment($ty),
            "id_kind!: module and type must match `[a-z][a-z0-9-]*`, at most 32 characters"
        );
    };
}

id_kind!(Household, "core", "household");
/// `stube:core:household:<uuid>`.
pub type HouseholdId = Id<Household>;
id_kind!(Account, "core", "account");
/// `stube:core:account:<uuid>`.
pub type AccountId = Id<Account>;
id_kind!(Session, "core", "session");
/// `stube:core:session:<uuid>`.
pub type SessionId = Id<Session>;

/// Deserializes any [`FromStr`](std::str::FromStr) value from a string.
struct ParseVisitor<T>(PhantomData<fn() -> T>);

impl<T> serde::de::Visitor<'_> for ParseVisitor<T>
where
    T: std::str::FromStr<Err = IdError>,
{
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a global id `stube:<module>:<type>:<uuid>`")
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<T, E> {
        v.parse().map_err(E::custom)
    }
}

impl<K: IdKind> serde::Serialize for Id<K> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de, K: IdKind> serde::Deserialize<'de> for Id<K> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(ParseVisitor(PhantomData))
    }
}

impl serde::Serialize for GlobalId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for GlobalId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(ParseVisitor(PhantomData))
    }
}

/// Typed IDs are stored as bare `uuid` values; the column fixes module and type.
mod pg {
    use sqlx::encode::IsNull;
    use sqlx::error::BoxDynError;
    use sqlx::postgres::{PgArgumentBuffer, PgHasArrayType, PgTypeInfo, PgValueRef};
    use sqlx::{Decode, Encode, Postgres, Type};
    use uuid::Uuid;

    use super::{Id, IdKind};

    impl<K: IdKind> Type<Postgres> for Id<K> {
        fn type_info() -> PgTypeInfo {
            <Uuid as Type<Postgres>>::type_info()
        }
    }

    impl<K: IdKind> PgHasArrayType for Id<K> {
        fn array_type_info() -> PgTypeInfo {
            <Uuid as PgHasArrayType>::array_type_info()
        }
    }

    impl<K: IdKind> Encode<'_, Postgres> for Id<K> {
        fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
            <Uuid as Encode<'_, Postgres>>::encode_by_ref(&self.0, buf)
        }
    }

    impl<K: IdKind> Decode<'_, Postgres> for Id<K> {
        fn decode(value: PgValueRef<'_>) -> Result<Self, BoxDynError> {
            Ok(Self::from_uuid(<Uuid as Decode<'_, Postgres>>::decode(
                value,
            )?)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

    #[test]
    fn renders_canonical_lowercase_global_id() {
        let uuid = Uuid::parse_str(&UUID.to_uppercase()).unwrap();

        let rendered = [
            (
                "household",
                HouseholdId::from_uuid(uuid).unwrap().to_string(),
            ),
            ("account", AccountId::from_uuid(uuid).unwrap().to_string()),
            ("session", SessionId::from_uuid(uuid).unwrap().to_string()),
        ];

        for (ty, id) in rendered {
            assert_eq!(id, format!("stube:core:{ty}:{UUID}"));
        }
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
                "stube:files:file:0193a4f2-7c1e-7b3a-0f00-4d2c1a7e5b10".to_owned(),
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
    fn serde_round_trips_the_string_form() {
        let text = format!("\"stube:core:household:{UUID}\"");
        let id: HouseholdId = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), text);

        let global: GlobalId = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&global).unwrap(), text);

        let error = serde_json::from_str::<HouseholdId>(&format!("\"stube:files:file:{UUID}\""))
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expected `stube:core:household`"),
            "{error}"
        );
        assert!(serde_json::from_str::<GlobalId>("\"stube:files:file\"").is_err());
    }

    #[test]
    fn stored_uuid_must_be_version_7() {
        use sqlx::postgres::PgHasArrayType;
        use sqlx::{Postgres, Type};

        let v4 = Uuid::parse_str("0193a4f2-7c1e-4b3a-9f00-4d2c1a7e5b10").unwrap();
        assert_eq!(HouseholdId::from_uuid(v4), Err(IdError::NotV7));
        assert_eq!(HouseholdId::from_uuid(Uuid::nil()), Err(IdError::NotV7));
        assert!(HouseholdId::from_uuid(Uuid::parse_str(UUID).unwrap()).is_ok());

        assert_eq!(
            <HouseholdId as Type<Postgres>>::type_info(),
            <Uuid as Type<Postgres>>::type_info()
        );
        assert_eq!(
            <HouseholdId as PgHasArrayType>::array_type_info(),
            <Uuid as PgHasArrayType>::array_type_info()
        );
    }

    #[test]
    fn event_ids_accept_deterministic_version_5() {
        let uuid = Uuid::parse_str("2ed6657d-e927-568b-95e1-2665a8aea6a2").unwrap();
        assert!(crate::events::EventId::from_uuid(uuid).is_ok());
        assert_eq!(HouseholdId::from_uuid(uuid), Err(IdError::NotV7));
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
