//! Lists, makes, changes and deletes tags. [`Tags::seen`] alone decides which tags exist for
//! a caller.
//!
//! An error of the database can hold the name of a tag, so [`failed`] logs its code only.

use serde::{Deserialize, Deserializer, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::collections::added::{NameRefused, valid_name};
use stube_sdk::mcp::ToolReplay;
use stube_sdk::{
    AccountId, CoreProblem, FieldError, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx,
    Principal, Problem, StoredResponse, TxScope,
};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

const MAX_NAME: usize = 50;
/// How many private tags one person has, and how many the household.
const MAX_TAGS: i64 = 200;

/// The colour of a tag, by name.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
#[schema(as = TagColour)]
pub(crate) enum Colour {
    Red,
    Orange,
    Green,
    Teal,
    Blue,
    Purple,
    Grey,
}

/// A tag as the caller sees it.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub(crate) struct Tag {
    /// `stube:core:tag:<uuid>`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its colour, or null for none.
    #[schema(required, value_type = Option<Colour>)]
    pub colour: Option<Colour>,
    /// Whether everyone in the household sees it. Otherwise only the caller does.
    pub household: bool,
    /// Whether the caller may rename, recolour and delete it.
    pub can_change: bool,
}

/// The caller's private tags and those of the household, by name.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct TagList {
    /// All of them.
    pub items: Vec<Tag>,
}

/// A tag to make.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewTag {
    /// 1 to 50 characters.
    name: String,
    /// None when left out.
    #[serde(default)]
    colour: Option<Colour>,
    /// True for a tag that everyone in the household sees and uses. Private when left out.
    #[serde(default)]
    #[schema(required = false)]
    household: bool,
}

/// What changes about a tag. What is left out stays as it is.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::option_option,
    reason = "null, a value and nothing at all mean three things"
)]
pub(crate) struct TagChange {
    /// 1 to 50 characters.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = String, required = false)]
    name: Option<String>,
    /// Null for no colour.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Colour>, required = false)]
    colour: Option<Option<Colour>>,
}

/// Tells null from a field that is left out.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// Where the answer to a keyed change is kept, together with the change.
pub(crate) enum Replay<'a> {
    Route(Option<&'a IdempotencyCompletion>),
    Tool(&'a ToolReplay),
}

impl Replay<'_> {
    /// `status` and `body` are what the route answers. None is a deletion.
    pub(crate) async fn save(
        &self,
        tx: &mut HouseholdTx,
        status: u16,
        body: Option<&impl Serialize>,
    ) -> Result<(), Problem> {
        let body = body.map(crate::tools::answer).transpose()?;
        match self {
            Self::Route(None) => Ok(()),
            Self::Tool(replay) => {
                let value = body.unwrap_or_else(crate::tools::deleted);
                replay.complete(tx, &value).await
            }
            Self::Route(Some(completion)) => {
                let json = ("content-type".to_owned(), "application/json".to_owned());
                let answer = StoredResponse {
                    status,
                    headers: body.iter().map(|_| json.clone()).collect(),
                    body: body
                        .map_or_else(String::new, |body| body.to_string())
                        .into(),
                };
                completion.complete(tx.conn(), &answer).await
            }
        }
    }
}

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct Row {
    pub(crate) id: Uuid,
    pub(crate) owner_id: Option<Uuid>,
    name: String,
    colour: Option<Colour>,
    created_by: Uuid,
}

/// One caller in one household transaction.
pub(crate) struct Tags {
    pub(crate) tx: HouseholdTx,
    pub(crate) account: AccountId,
    /// May `edit` the household, which guests may not.
    pub(crate) member: bool,
    manages: bool,
}

impl Tags {
    /// # Errors
    ///
    /// `forbidden` for a guest of a link, who has no account, and `household-required` for a
    /// token bound to no household.
    pub(crate) async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
        let household = ObjectRef::new("core/household", tx.household().uuid());
        let authz = ctx.authz()?;
        let manages = authz
            .check(&mut tx, principal, "manage", &household)
            .await?;
        let member = manages || authz.check(&mut tx, principal, "edit", &household).await?;
        Ok(Self {
            tx,
            account,
            member,
            manages,
        })
    }

    /// The tags that exist for the caller, or the one called `id` of them: their private ones
    /// and those of the household.
    pub(crate) async fn seen(&mut self, id: Option<Uuid>) -> Result<Vec<Row>, Problem> {
        sqlx::query_as(
            "SELECT id, owner_id, name, colour, created_by FROM core.tags \
             WHERE household_id = $1 AND (owner_id IS NULL OR owner_id = $2) \
               AND ($3::uuid IS NULL OR id = $3) \
             ORDER BY name_key, owner_id NULLS LAST",
        )
        .bind(self.tx.household().uuid())
        .bind(self.account.uuid())
        .bind(id)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|error| failed(&error))
    }

    fn can_change(&self, row: &Row) -> bool {
        row.owner_id.is_some()
            || self.member && (self.manages || row.created_by == self.account.uuid())
    }

    pub(crate) fn shown(&self, row: Row) -> Tag {
        Tag {
            can_change: self.can_change(&row),
            id: format!("stube:core:tag:{}", row.id),
            household: row.owner_id.is_none(),
            name: row.name,
            colour: row.colour,
        }
    }

    pub(crate) async fn find(&mut self, id: &str) -> Result<Row, Problem> {
        let unknown = || Problem::core(CoreProblem::NotFound);
        let id: GlobalId = id.parse().map_err(|_| unknown())?;
        if id.module() != "core" || id.type_name() != "tag" {
            return Err(unknown());
        }
        self.seen(Some(id.uuid())).await?.pop().ok_or_else(unknown)
    }

    async fn find_to_change(&mut self, id: &str) -> Result<Row, Problem> {
        let row = self.find(id).await?;
        if self.can_change(&row) {
            Ok(row)
        } else {
            Err(Problem::core(CoreProblem::Forbidden))
        }
    }

    pub(crate) async fn list(mut self) -> Result<TagList, Problem> {
        let rows = self.seen(None).await?;
        let items = rows.into_iter().map(|row| self.shown(row)).collect();
        self.tx.commit().await?;
        Ok(TagList { items })
    }

    pub(crate) async fn create(mut self, new: NewTag, replay: Replay<'_>) -> Result<Tag, Problem> {
        let name = checked(&new.name)?;
        if new.household && !self.member {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let owner = (!new.household).then(|| self.account.uuid());
        let key = name_key(&name);
        self.name_alone(owner).await?;
        self.name_is_free(owner, &key, None).await?;
        self.room_for_one(owner).await?;
        let row: Row = sqlx::query_as(
            "INSERT INTO core.tags (household_id, id, owner_id, name, name_key, colour, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id, owner_id, name, colour, created_by",
        )
        .bind(self.tx.household().uuid())
        .bind(Uuid::now_v7())
        .bind(owner)
        .bind(name)
        .bind(key)
        .bind(new.colour)
        .bind(self.account.uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        self.finish(row, 201, replay).await
    }

    pub(crate) async fn update(
        mut self,
        id: &str,
        change: TagChange,
        replay: Replay<'_>,
    ) -> Result<Tag, Problem> {
        let row = self.find_to_change(id).await?;
        let name = change.name.as_deref().map(checked).transpose()?;
        let key = name.as_deref().map(name_key);
        if let Some(key) = &key {
            self.name_alone(row.owner_id).await?;
            self.name_is_free(row.owner_id, key, Some(row.id)).await?;
        }
        let row: Option<Row> = sqlx::query_as(
            "UPDATE core.tags SET name = coalesce($3, name), name_key = coalesce($4, name_key), \
               colour = CASE WHEN $5 THEN $6 ELSE colour END \
             WHERE household_id = $1 AND id = $2 \
             RETURNING id, owner_id, name, colour, created_by",
        )
        .bind(self.tx.household().uuid())
        .bind(row.id)
        .bind(name)
        .bind(key)
        .bind(change.colour.is_some())
        .bind(change.colour.flatten())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        let row = row.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        self.finish(row, 200, replay).await
    }

    pub(crate) async fn delete(mut self, id: &str, replay: Replay<'_>) -> Result<(), Problem> {
        let row = self.find_to_change(id).await?;
        let gone = sqlx::query("DELETE FROM core.tags WHERE household_id = $1 AND id = $2")
            .bind(self.tx.household().uuid())
            .bind(row.id)
            .execute(self.tx.conn())
            .await
            .map_err(|error| failed(&error))?;
        if gone.rows_affected() == 0 {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        replay.save(&mut self.tx, 204, None::<&Tag>).await?;
        self.tx.commit().await?;
        Ok(())
    }

    /// The name of a tag and whether the household has it, or none when the caller does not
    /// see it.
    pub(crate) async fn named(&mut self, id: &str) -> Option<(String, bool)> {
        let row = self.find(id).await.ok()?;
        Some((row.name, row.owner_id.is_none()))
    }

    async fn finish(mut self, row: Row, status: u16, replay: Replay<'_>) -> Result<Tag, Problem> {
        let tag = self.shown(row);
        replay.save(&mut self.tx, status, Some(&tag)).await?;
        self.tx.commit().await?;
        Ok(tag)
    }

    /// Lets one request at a time name a tag of `owner`. So none breaks a unique index, whose
    /// error would write the name to the log of the database.
    async fn name_alone(&mut self, owner: Option<Uuid>) -> Result<(), Problem> {
        let owner = owner.unwrap_or_default();
        self.one_at_a_time(&owner.to_string()).await
    }

    /// Lets one request at a time in this household do `what`, until it ends.
    pub(crate) async fn one_at_a_time(&mut self, what: &str) -> Result<(), Problem> {
        let lock = format!("tags:{}:{what}", self.tx.household().uuid());
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(lock)
            .execute(self.tx.conn())
            .await
            .map_err(|error| failed(&error))?;
        Ok(())
    }

    async fn name_is_free(
        &mut self,
        owner: Option<Uuid>,
        key: &str,
        except: Option<Uuid>,
    ) -> Result<(), Problem> {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM core.tags WHERE household_id = $1 \
               AND owner_id IS NOT DISTINCT FROM $2 AND name_key = $3 AND id IS DISTINCT FROM $4)",
        )
        .bind(self.tx.household().uuid())
        .bind(owner)
        .bind(key)
        .bind(except)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        if taken {
            return Err(Problem::core(CoreProblem::Conflict)
                .with_detail("there is already a tag with this name"));
        }
        Ok(())
    }

    async fn room_for_one(&mut self, owner: Option<Uuid>) -> Result<(), Problem> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.tags \
             WHERE household_id = $1 AND owner_id IS NOT DISTINCT FROM $2",
        )
        .bind(self.tx.household().uuid())
        .bind(owner)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        if count >= MAX_TAGS {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        Ok(())
    }
}

/// The name without spaces around it.
fn checked(name: &str) -> Result<String, Problem> {
    let refused = |why: &str| Err(Problem::validation([FieldError::new("/name", why)]));
    match valid_name(name, MAX_NAME) {
        Ok(name) => Ok(name),
        // Only collections keep the words Private and Household for themselves.
        Err(NameRefused::Reserved) => Ok(name.trim().to_owned()),
        Err(NameRefused::Length) => refused("must have 1 to 50 characters"),
        Err(_) => refused("has a character that hides or reorders text"),
    }
}

/// Equal for names that differ only in case or in how Unicode writes them.
fn name_key(name: &str) -> String {
    let same: String = name.nfkc().collect();
    caseless::default_case_fold_str(&same).nfkc().collect()
}

pub(crate) fn failed(error: &sqlx::Error) -> Problem {
    stube_sdk::database::note(error);
    let code = error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code);
    tracing::error!(code = code.as_deref(), "a statement on tags failed");
    Problem::core(CoreProblem::Internal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_compared_without_case_and_width() {
        assert_eq!(name_key("Straße"), name_key("STRASSE"));
        assert_eq!(name_key("ＦＬＡＴ"), name_key("flat"));
        assert_eq!(name_key("e\u{301}"), name_key("É"));
        assert_ne!(name_key("Flat"), name_key("Flat 2"));
    }

    #[test]
    fn a_tag_may_be_called_private() {
        assert_eq!(checked(" Private ").ok().as_deref(), Some("Private"));
    }
}
