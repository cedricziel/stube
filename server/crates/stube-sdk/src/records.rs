//! Typed household collections. The host binds the module and owns transactions.
use crate::{BoxFuture, CoreProblem, HouseholdTx, IdempotencyCompletion, Principal, Problem};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use uuid::Uuid;

/// The caller's current collection rights.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// May manage access and the schema.
    Owner,
    /// May read and write rows.
    Editor,
    /// May read rows.
    Reader,
}

/// Supported column types. The wire names are also the database kind names.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// UTF-8 text.
    Text,
    /// Exact signed decimal string, preserving fractional zeros.
    Decimal,
    /// True or false.
    Boolean,
    /// ISO calendar date.
    Date,
}

/// A typed cell. A blank is represented by the absence of a cell.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// Up to 64 KiB of UTF-8.
    Text(String),
    /// Decimal notation without an exponent or redundant leading zeros.
    Decimal(String),
    /// Native Boolean.
    Boolean(bool),
    /// ISO calendar date (YYYY-MM-DD).
    Date(String),
}

impl FieldKind {
    /// Validate a cell or filter without coercion.
    #[must_use]
    pub fn accepts(self, value: &Value) -> bool {
        match (self, value) {
            (Self::Text, Value::Text(s)) => s.len() <= 65_536 && !s.contains('\0'),
            (Self::Boolean, Value::Boolean(_)) => true,
            (Self::Decimal, Value::Decimal(s)) => {
                let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
                let unsigned = s.strip_prefix('-').unwrap_or(s);
                let (whole, fraction) = unsigned.split_once('.').unzip();
                let integer = whole.unwrap_or(unsigned);
                s.len() <= 256
                    && digits(integer)
                    && (integer == "0" || !integer.starts_with('0'))
                    && fraction.is_none_or(digits)
            }
            (Self::Date, Value::Date(s)) => {
                let Ok(format) =
                    time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
                else {
                    return false;
                };
                s.len() == 10
                    && time::Date::parse(s, &format)
                        .is_ok_and(|date| date.year() > 0 && date.to_string() == *s)
            }
            _ => false,
        }
    }
}

/// One column in display order. Names can change without rewriting cells.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Field {
    /// Stable key used in rows and filters.
    pub id: Uuid,
    /// Display name unique within this collection.
    pub name: String,
    /// Immutable type.
    pub kind: FieldKind,
}

/// One conditional schema edit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SchemaChange {
    /// Rename the collection.
    Rename(String),
    /// Append an optional field.
    Add {
        /// Unique label.
        name: String,
        /// Value type.
        kind: FieldKind,
    },
    /// Relabel a field without changing its ID or position.
    RenameField {
        /// Existing field.
        id: Uuid,
        /// New label.
        name: String,
    },
    /// Requests to convert existing columns fail validation without modifying rows.
    ChangeType {
        /// Existing field.
        id: Uuid,
        /// Requested replacement type.
        kind: FieldKind,
    },
}

/// Metadata visible to one member.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    /// Module-local collection ID.
    pub id: Uuid,
    /// Display name.
    pub title: String,
    /// Conditional revision, starting at one.
    pub revision: i64,
    /// Effective rights of the requesting member.
    pub role: Role,
    /// Fields in display order.
    #[serde(default)]
    pub fields: Vec<Field>,
}

/// A direct grant to a current member. Ownership cannot be transferred.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    /// Recipient in the current household.
    pub account_id: crate::AccountId,
    /// Reader or editor.
    pub role: Role,
}

/// The host reserves the collection type in every Records module's namespace.
#[cfg(feature = "core-mint")]
#[must_use]
pub fn collection_type() -> crate::authz::AuthzTypeDef {
    use crate::authz::{AuthzTypeDef, SubjectType};
    AuthzTypeDef::new("collection")
        .relation("owner", [SubjectType::ACCOUNT])
        .relation("reader", [SubjectType::ACCOUNT])
        .relation("editor", [SubjectType::ACCOUNT])
        .permission("view", ["owner", "editor", "reader"])
        .permission("edit", ["owner", "editor"])
        .visibility("view")
}

/// A row keyed by stable field IDs. Blank cells are omitted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Module-local row ID.
    pub id: Uuid,
    /// Row revision, independent of the schema revision.
    pub revision: i64,
    /// Populated cells only.
    pub cells: BTreeMap<Uuid, Value>,
}

/// The terminal revision of a removed row.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Deleted {
    /// Removed row ID.
    pub id: Uuid,
    /// One beyond the last stored revision.
    pub revision: i64,
}

/// Visibility follows the parent collection, including for deleted changes.
#[cfg(feature = "core-mint")]
#[must_use]
pub fn record_type(module: &str) -> crate::authz::AuthzTypeDef {
    use crate::authz::{AuthzTypeDef, SubjectType};
    AuthzTypeDef::new("record")
        .relation(
            "parent",
            [SubjectType::type_(format!("{module}/collection"))],
        )
        .structural_relation("parent")
        .permission("view", ["parent->view"])
        .visibility("view")
}

/// One equality filter and one ordered column, with blanks last and ID ties.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Query {
    /// Match this field and typed value.
    pub filter: Option<(Uuid, Value)>,
    /// Order by this field or by row ID when absent.
    pub sort_field: Option<Uuid>,
    /// Reverse the primary order.
    pub descending: bool,
    /// Defaults to 50. Only 1 through 100 are accepted.
    pub limit: Option<u16>,
    /// Opaque continuation from an earlier page of the same query.
    pub cursor: Option<String>,
}

/// A page of matching rows.
pub type Page = crate::Page<Row>;

/// The host-resolved global references a comparison reads.
///
/// All four IDs belong to the bound module. The collection is user-managed,
/// the row is live in that collection and both fields are distinct decimals.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComparisonSource {
    /// Global ID of the collection.
    pub collection: crate::GlobalId,
    /// Global ID of the live row in that collection.
    pub row: crate::GlobalId,
    /// Global ID of the stock decimal field.
    pub stock: crate::GlobalId,
    /// Global ID of the minimum decimal field.
    pub minimum: crate::GlobalId,
}

/// A member's confirmed comparison before the host binds it to an execution.
#[derive(Clone, PartialEq, Eq)]
pub struct ComparisonApproval {
    /// Global ID of the comparison rule.
    pub rule: crate::GlobalId,
    /// The exact approved rule generation.
    pub generation: i64,
    /// The comparison binding UUID.
    pub binding: Uuid,
    /// The registered consumer subscriber.
    pub consumer: String,
    /// The confirmed comparison source.
    pub source: ComparisonSource,
    /// The approved action.
    pub action: String,
    /// The approved target object.
    pub target: crate::GlobalId,
    /// The confirmed action input.
    pub input: serde_json::Value,
}

impl fmt::Debug for ComparisonApproval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComparisonApproval").finish_non_exhaustive()
    }
}

/// A comparison a module asks the host to check under a member's current access.
#[derive(Clone, PartialEq, Eq)]
pub struct ComparisonCheck {
    /// The comparison source.
    pub source: ComparisonSource,
    /// The action the rule runs.
    pub action: String,
    /// The target object.
    pub target: crate::GlobalId,
    /// The action input.
    pub input: serde_json::Value,
}

impl fmt::Debug for ComparisonCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComparisonCheck").finish_non_exhaustive()
    }
}

/// Host-owned comparison approvals and bindings.
pub trait ComparisonApprovals: Send + Sync {
    /// Confirms `approval` for `actor` inside the household transaction `tx`.
    fn confirm<'a>(
        &'a self,
        actor: &'a Principal,
        tx: &'a mut HouseholdTx,
        approval: ComparisonApproval,
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// Checks `check` for `actor` inside `tx`. Takes the collection lock first; call
    /// before locking the caller's rule.
    fn check<'a>(
        &'a self,
        _actor: &'a Principal,
        _tx: &'a mut HouseholdTx,
        _check: &'a ComparisonCheck,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Forbidden)) })
    }

    /// Binds `source` to `binding`, `generation` and `consumer` for `actor` inside `tx`.
    /// Takes the collection lock first; call before locking the caller's rule.
    fn bind<'a>(
        &'a self,
        _actor: &'a Principal,
        _tx: &'a mut HouseholdTx,
        _source: &'a ComparisonSource,
        _binding: Uuid,
        _generation: i64,
        _consumer: &'a str,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Forbidden)) })
    }

    /// Disables the binding for `actor` inside `tx`, even after access to the source is
    /// lost. Takes the collection lock first; call before locking the caller's rule.
    fn disable<'a>(
        &'a self,
        _actor: &'a Principal,
        _tx: &'a mut HouseholdTx,
        _binding: Uuid,
        _generation: i64,
        _consumer: &'a str,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Forbidden)) })
    }
}

/// A single authorized inventory snapshot. Drop it to cancel a download.
pub trait Snapshot: Send {
    /// Complete UTF-8 schema.json with format version, collection and ordered fields.
    fn schema(&self) -> &[u8];
    /// A bounded chunk of complete UTF-8 rows.jsonl lines, or None at EOF.
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, Problem>>;
}

/// Module-bound storage. Pass the gateway completion on keyed mutations.
/// Before replaying stored JSON, open the collection and recheck current rights.
pub trait Records: Send + Sync {
    /// Start a fresh read snapshot only after checking current access.
    fn export<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Box<dyn Snapshot>, Problem>>;
    /// Read one bounded page, checking current access even on continuation.
    fn query<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
        query: Query,
    ) -> BoxFuture<'a, Result<Page, Problem>>;
    /// Add a fully validated row.
    fn insert<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        cells: BTreeMap<Uuid, Value>,
    ) -> BoxFuture<'a, Result<Row, Problem>>;
    /// Read one row in the authorized collection.
    fn get<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
        row: Uuid,
    ) -> BoxFuture<'a, Result<Row, Problem>>;
    /// Change supplied cells only. None clears a cell.
    fn patch<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        row: Uuid,
        revision: i64,
        cells: BTreeMap<Uuid, Option<Value>>,
    ) -> BoxFuture<'a, Result<Row, Problem>>;
    /// Remove a row at its current revision.
    fn delete<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        row: Uuid,
        revision: i64,
    ) -> BoxFuture<'a, Result<Deleted, Problem>>;

    /// Change a user-managed schema as its owner at the given revision.
    fn alter<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        revision: i64,
        change: SchemaChange,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Inspect direct grants as the owner.
    fn grants<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Grant>, Problem>>;
    /// Set a member's grant or revoke it with `None`. Requires the current revision.
    fn grant<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        id: Uuid,
        revision: i64,
        account: crate::AccountId,
        role: Option<Role>,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Create a private collection owned by the caller.
    fn create<'a>(
        &'a self,
        actor: &'a Principal,
        completion: Option<&'a IdempotencyCompletion>,
        title: &'a str,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Hidden and unknown IDs both return not-found.
    fn open<'a>(
        &'a self,
        actor: &'a Principal,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Collection, Problem>>;
    /// Discover only collections this caller can read.
    fn list<'a>(&'a self, actor: &'a Principal) -> BoxFuture<'a, Result<Vec<Collection>, Problem>>;
}

#[cfg(test)]
mod tests {
    use super::{FieldKind, Value};

    #[test]
    fn records_validate_values_without_coercion() {
        assert!(FieldKind::Date.accepts(&Value::Date("2024-02-29".into())));
        assert!(!FieldKind::Date.accepts(&Value::Date("2025-02-29".into())));
        assert!(!FieldKind::Decimal.accepts(&Value::Text("2".into())));
        assert!(FieldKind::Decimal.accepts(&Value::Decimal("-0.1200".into())));
        for value in ["01", "1e2", "NaN", "1.", "-"] {
            assert!(!FieldKind::Decimal.accepts(&Value::Decimal(value.into())));
        }
        assert!(!FieldKind::Text.accepts(&Value::Text("x".repeat(65_537))));
        assert!(FieldKind::Boolean.accepts(&Value::Boolean(false)));
    }
}
