//! Records as a component sees them: always as the calling member, and never more than the
//! action declared (design D5 and D6).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use stube_sdk::records::{self as sdk, Records, Role};
use stube_sdk::{AccountId, CoreProblem, FieldError, Principal, Problem};
use tokio::sync::OwnedSemaphorePermit;
use uuid::Uuid;
use wasmtime::component::Resource;

use crate::bindings::stube::core::records as wit;
use crate::state::State;

type Answer<T> = wasmtime::Result<Result<T, wit::Problem>>;

/// What an action declared that it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Rights {
    /// It only reads.
    Read,
    /// It also changes records, but removes none.
    Write,
    /// It also deletes records and removes grants.
    Delete,
}

/// Who calls, and what the call may do. The component can neither see nor change this.
#[derive(Clone)]
pub struct Caller {
    /// The storage of this module.
    pub records: Arc<dyn Records>,
    /// The member, in their household.
    pub actor: Principal,
    /// What the called action declared.
    pub rights: Rights,
}

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller")
            .field("rights", &self.rights)
            .finish_non_exhaustive()
    }
}

/// The collections whose data a call could read, each with the highest role that the member had
/// during it. A stored answer may only be repeated to a member who still has all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen(pub BTreeMap<Uuid, Role>);

impl Seen {
    fn add(&mut self, collection: &sdk::Collection) {
        match self.0.entry(collection.id) {
            Entry::Vacant(entry) => {
                entry.insert(collection.role);
            }
            Entry::Occupied(mut entry) => {
                if rank(collection.role) > rank(*entry.get()) {
                    entry.insert(collection.role);
                }
            }
        }
    }
}

/// Orders roles by what they allow.
pub(crate) const fn rank(role: Role) -> u8 {
    match role {
        Role::Reader => 0,
        Role::Editor => 1,
        Role::Owner => 2,
    }
}

/// An opened collection. The storage checks the grant again on every use.
#[derive(Debug)]
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub struct Collection(Uuid);

/// A running export, and its turn.
#[expect(unreachable_pub, reason = "the generated bindings re-export it")]
pub struct Snapshot {
    rows: Box<dyn sdk::Snapshot>,
    _turn: OwnedSemaphorePermit,
}

impl Caller {
    fn need(&self, rights: Rights) -> Result<(), Problem> {
        if self.rights < rights {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok(())
    }
}

/// The answer at startup, when no member calls.
fn nobody() -> wit::Problem {
    Problem::core(CoreProblem::NotReady).into()
}

impl State {
    /// Whoever holds a collection got it as a member.
    fn caller(&self) -> wasmtime::Result<&Caller> {
        self.caller
            .as_ref()
            .ok_or_else(|| wasmtime::Error::msg("a collection without a caller"))
    }

    fn id(&self, collection: &Resource<Collection>) -> wasmtime::Result<Uuid> {
        Ok(self.table.get(collection)?.0)
    }

    /// Remembers a change. Only a refusal says that nothing was saved.
    fn noted<T>(&mut self, change: Result<T, Problem>) -> Result<T, Problem> {
        let refused = matches!(&change, Err(problem) if problem.status().is_client_error());
        self.changed |= !refused;
        change
    }

    fn described(
        &mut self,
        found: Result<sdk::Collection, Problem>,
    ) -> Result<wit::Metadata, wit::Problem> {
        let found = found?;
        self.seen.add(&found);
        Ok(found.into())
    }

    fn opened(&mut self, found: Result<sdk::Collection, Problem>) -> Answer<Resource<Collection>> {
        Ok(match found {
            Ok(found) => {
                self.seen.add(&found);
                Ok(self.table.push(Collection(found.id))?)
            }
            Err(problem) => Err(problem.into()),
        })
    }
}

impl wit::Host for State {
    async fn create(&mut self, title: String) -> Answer<Resource<Collection>> {
        let Some(caller) = &self.caller else {
            return Ok(Err(nobody()));
        };
        let made = match caller.need(Rights::Write) {
            Ok(()) => caller.records.create(&caller.actor, None, &title).await,
            Err(problem) => Err(problem),
        };
        let made = self.noted(made);
        self.opened(made)
    }

    async fn open(&mut self, id: String) -> Answer<Resource<Collection>> {
        let Some(caller) = &self.caller else {
            return Ok(Err(nobody()));
        };
        let found = match object(&id) {
            Ok(id) => caller.records.open(&caller.actor, id).await,
            Err(problem) => Err(problem),
        };
        self.opened(found)
    }

    async fn discover(&mut self) -> Answer<Vec<wit::Metadata>> {
        let Some(caller) = &self.caller else {
            return Ok(Err(nobody()));
        };
        let found = caller.records.list(&caller.actor).await;
        Ok(found.map_err(Into::into).map(|found| {
            for collection in &found {
                self.seen.add(collection);
            }
            found.into_iter().map(Into::into).collect()
        }))
    }
}

impl wit::HostSnapshot for State {
    fn schema(&mut self, snapshot: Resource<Snapshot>) -> wasmtime::Result<Vec<u8>> {
        Ok(self.table.get(&snapshot)?.rows.schema().to_vec())
    }

    async fn next(&mut self, snapshot: Resource<Snapshot>) -> Answer<Option<Vec<u8>>> {
        let snapshot = self.table.get_mut(&snapshot)?;
        Ok(snapshot.rows.next().await.map_err(Into::into))
    }

    fn drop(&mut self, snapshot: Resource<Snapshot>) -> wasmtime::Result<()> {
        self.table.delete(snapshot)?;
        self.exporting = false;
        Ok(())
    }
}

impl wit::HostCollection for State {
    /// Each holds a database connection until it is dropped, so a call has one at a time and
    /// waits until few enough run in the whole server.
    async fn export(&mut self, collection: Resource<Collection>) -> Answer<Resource<Snapshot>> {
        let id = self.id(&collection)?;
        if self.exporting {
            return Ok(Err(Problem::core(CoreProblem::RateLimited).into()));
        }
        let turn = Arc::clone(&self.exports).acquire_owned().await?;
        let caller = self.caller()?;
        let started = caller.records.export(&caller.actor, id).await;
        Ok(match started {
            Ok(snapshot) => {
                let snapshot = self.table.push(Snapshot {
                    rows: snapshot,
                    _turn: turn,
                })?;
                self.exporting = true;
                Ok(snapshot)
            }
            Err(problem) => Err(problem.into()),
        })
    }

    async fn query(
        &mut self,
        collection: Resource<Collection>,
        options: wit::QueryOptions,
    ) -> Answer<wit::Page> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        Ok(async {
            let page = records.query(actor, id, options.try_into()?).await?;
            Ok(wit::Page {
                items: page.items.into_iter().map(Into::into).collect(),
                next_cursor: page.next_cursor,
            })
        }
        .await
        .map_err(|problem: Problem| problem.into()))
    }

    async fn insert(
        &mut self,
        collection: Resource<Collection>,
        cells: Vec<(String, wit::CellValue)>,
    ) -> Answer<wit::Row> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        let change = async {
            caller.need(Rights::Write)?;
            let cells = fields(cells, Into::into)?;
            Ok(records.insert(actor, None, id, cells).await?.into())
        }
        .await;
        Ok(self.noted(change).map_err(Into::into))
    }

    async fn get(&mut self, collection: Resource<Collection>, row: String) -> Answer<wit::Row> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        Ok(
            async { Ok(records.get(actor, id, object(&row)?).await?.into()) }
                .await
                .map_err(|problem: Problem| problem.into()),
        )
    }

    async fn patch(
        &mut self,
        collection: Resource<Collection>,
        row: String,
        revision: i64,
        cells: Vec<(String, Option<wit::CellValue>)>,
    ) -> Answer<wit::Row> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        let change = async {
            caller.need(Rights::Write)?;
            let (row, cells) = (object(&row)?, fields(cells, |cell| cell.map(Into::into))?);
            let changed = records.patch(actor, None, id, row, revision, cells);
            Ok(changed.await?.into())
        }
        .await;
        Ok(self.noted(change).map_err(Into::into))
    }

    async fn delete(
        &mut self,
        collection: Resource<Collection>,
        row: String,
        revision: i64,
    ) -> Answer<wit::Deleted> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        let change = async {
            caller.need(Rights::Delete)?;
            let deleted = records.delete(actor, None, id, object(&row)?, revision);
            let deleted = deleted.await?;
            Ok(wit::Deleted {
                id: deleted.id.to_string(),
                revision: deleted.revision,
            })
        }
        .await;
        Ok(self.noted(change).map_err(Into::into))
    }

    async fn alter(
        &mut self,
        collection: Resource<Collection>,
        revision: i64,
        change: wit::SchemaChange,
    ) -> Answer<wit::Metadata> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        let changed = async {
            caller.need(Rights::Write)?;
            let change = change.try_into()?;
            records.alter(actor, None, id, revision, change).await
        }
        .await;
        let changed = self.noted(changed);
        Ok(self.described(changed))
    }

    async fn grants(&mut self, collection: Resource<Collection>) -> Answer<Vec<wit::Grant>> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let grants = caller.records.grants(&caller.actor, id).await;
        Ok(grants
            .map(|grants| grants.into_iter().map(Into::into).collect())
            .map_err(Into::into))
    }

    async fn set_grant(
        &mut self,
        collection: Resource<Collection>,
        revision: i64,
        account: String,
        access: Option<wit::Role>,
    ) -> Answer<wit::Metadata> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let (records, actor) = (&caller.records, &caller.actor);
        let changed = async {
            caller.need(match access {
                Some(_) => Rights::Write,
                None => Rights::Delete,
            })?;
            let account: AccountId = account
                .parse()
                .map_err(|_| invalid("/account-id", "not an account ID"))?;
            let role = access.map(Into::into);
            records
                .grant(actor, None, id, revision, account, role)
                .await
        }
        .await;
        let changed = self.noted(changed);
        Ok(self.described(changed))
    }

    async fn describe(&mut self, collection: Resource<Collection>) -> Answer<wit::Metadata> {
        let id = self.id(&collection)?;
        let caller = self.caller()?;
        let found = caller.records.open(&caller.actor, id).await;
        Ok(self.described(found))
    }

    fn drop(&mut self, collection: Resource<Collection>) -> wasmtime::Result<()> {
        self.table.delete(collection)?;
        Ok(())
    }
}

/// The ID of a collection or row. One that cannot exist is as unknown as any other.
fn object(id: &str) -> Result<Uuid, Problem> {
    id.parse().map_err(|_| Problem::core(CoreProblem::NotFound))
}

fn invalid(pointer: &str, detail: &str) -> Problem {
    Problem::validation([FieldError::new(pointer, detail)])
}

fn field(id: &str) -> Result<Uuid, Problem> {
    id.parse().map_err(|_| invalid("/field", "not a field ID"))
}

fn fields<T, U>(
    cells: Vec<(String, T)>,
    convert: impl Fn(T) -> U,
) -> Result<BTreeMap<Uuid, U>, Problem> {
    let mut found = BTreeMap::new();
    for (id, cell) in cells {
        if found.insert(field(&id)?, convert(cell)).is_some() {
            return Err(invalid("/cells", "a field is given twice"));
        }
    }
    Ok(found)
}

impl From<Problem> for wit::Problem {
    fn from(problem: Problem) -> Self {
        Self {
            status: problem.status().as_u16(),
            type_uri: problem.type_uri().to_owned(),
        }
    }
}

impl From<Role> for wit::Role {
    fn from(role: Role) -> Self {
        match role {
            Role::Owner => Self::Owner,
            Role::Editor => Self::Editor,
            Role::Reader => Self::Reader,
        }
    }
}

impl From<wit::Role> for Role {
    fn from(role: wit::Role) -> Self {
        match role {
            wit::Role::Owner => Self::Owner,
            wit::Role::Editor => Self::Editor,
            wit::Role::Reader => Self::Reader,
        }
    }
}

impl From<sdk::FieldKind> for wit::FieldKind {
    fn from(kind: sdk::FieldKind) -> Self {
        match kind {
            sdk::FieldKind::Text => Self::Text,
            sdk::FieldKind::Decimal => Self::Decimal,
            sdk::FieldKind::Boolean => Self::Boolean,
            sdk::FieldKind::Date => Self::Date,
        }
    }
}

impl From<wit::FieldKind> for sdk::FieldKind {
    fn from(kind: wit::FieldKind) -> Self {
        match kind {
            wit::FieldKind::Text => Self::Text,
            wit::FieldKind::Decimal => Self::Decimal,
            wit::FieldKind::Boolean => Self::Boolean,
            wit::FieldKind::Date => Self::Date,
        }
    }
}

impl From<sdk::Value> for wit::CellValue {
    fn from(value: sdk::Value) -> Self {
        match value {
            sdk::Value::Text(value) => Self::Text(value),
            sdk::Value::Decimal(value) => Self::Decimal(value),
            sdk::Value::Boolean(value) => Self::Boolean(value),
            sdk::Value::Date(value) => Self::Date(value),
        }
    }
}

impl From<wit::CellValue> for sdk::Value {
    fn from(value: wit::CellValue) -> Self {
        match value {
            wit::CellValue::Text(value) => Self::Text(value),
            wit::CellValue::Decimal(value) => Self::Decimal(value),
            wit::CellValue::Boolean(value) => Self::Boolean(value),
            wit::CellValue::Date(value) => Self::Date(value),
        }
    }
}

impl From<sdk::Collection> for wit::Metadata {
    fn from(collection: sdk::Collection) -> Self {
        Self {
            id: collection.id.to_string(),
            title: collection.title,
            revision: collection.revision,
            access: collection.role.into(),
            fields: collection
                .fields
                .into_iter()
                .map(|field| wit::Field {
                    id: field.id.to_string(),
                    name: field.name,
                    kind: field.kind.into(),
                })
                .collect(),
        }
    }
}

impl From<sdk::Row> for wit::Row {
    fn from(row: sdk::Row) -> Self {
        Self {
            id: row.id.to_string(),
            revision: row.revision,
            cells: row
                .cells
                .into_iter()
                .map(|(field, value)| (field.to_string(), value.into()))
                .collect(),
        }
    }
}

impl From<sdk::Grant> for wit::Grant {
    fn from(grant: sdk::Grant) -> Self {
        Self {
            account_id: grant.account_id.to_string(),
            access: grant.role.into(),
        }
    }
}

impl TryFrom<wit::QueryOptions> for sdk::Query {
    type Error = Problem;

    fn try_from(options: wit::QueryOptions) -> Result<Self, Problem> {
        Ok(Self {
            filter: options
                .filter
                .map(|(id, value)| Ok::<_, Problem>((field(&id)?, value.into())))
                .transpose()?,
            sort_field: options.sort_field.as_deref().map(field).transpose()?,
            descending: options.descending,
            limit: options.limit,
            cursor: options.cursor,
        })
    }
}

impl TryFrom<wit::SchemaChange> for sdk::SchemaChange {
    type Error = Problem;

    fn try_from(change: wit::SchemaChange) -> Result<Self, Problem> {
        Ok(match change {
            wit::SchemaChange::Rename(title) => Self::Rename(title),
            wit::SchemaChange::Add((name, kind)) => Self::Add {
                name,
                kind: kind.into(),
            },
            wit::SchemaChange::RenameField((id, name)) => Self::RenameField {
                id: field(&id)?,
                name,
            },
            wit::SchemaChange::ChangeType((id, kind)) => Self::ChangeType {
                id: field(&id)?,
                kind: kind.into(),
            },
        })
    }
}
