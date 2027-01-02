//! The books of a caller are always bound to one authorized request transaction.

use crate::{
    Card, birthdays,
    books::{ADDED, COLLECTIONS, ContactBookKind, Place},
    kept::{self, DeletedCard, Reason},
    search::Words,
    summaries,
};
use stube_sdk::{
    AccountId, CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem,
    collections::{added::Row, hold_access},
    db::sqlx::{self, types::Json},
    scope::{HouseholdTx, TxScope},
};
use uuid::Uuid;

/// How many contacts a book holds.
pub(crate) const MOST_CARDS: i64 = 10_000;

type DeletedRow = (
    String,
    String,
    String,
    Option<Json<serde_json::Value>>,
    Option<Uuid>,
    i64,
);

/// The card at an address, locked for an unconditional write.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct LockedCard {
    pub(crate) id: Option<Uuid>,
    pub(crate) etag: Uuid,
    pub(crate) uid: String,
    pub(crate) payload: String,
    pub(crate) summary: Option<Json<serde_json::Value>>,
    pub(crate) revision: i64,
}

/// A request transaction with household membership and token scopes checked, and the address
/// books that the caller may use. Every query names one of them.
#[derive(Debug)]
pub struct Books {
    pub(crate) tx: HouseholdTx,
    /// Missing for a guest.
    pub(crate) shared: Option<Place>,
    pub(crate) private: Option<Place>,
    /// Those that a person added and the caller can see, the oldest first.
    pub(crate) added: Vec<Row>,
    /// For the search index, which every change follows.
    pub(crate) ctx: ModuleCtx,
    pub(crate) caller: Uuid,
    read: bool,
    /// Whether this token may change contacts at all.
    pub(crate) edits: bool,
    /// Whether this request changes something.
    pub(crate) write: bool,
}

fn failed() -> Problem {
    Problem::core(CoreProblem::PreconditionFailed)
}

// SQL diagnostics can include a contact's UID or a failing row.
#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(database_error)`, which passes the error by value"
)]
pub(crate) fn database_error(error: sqlx::Error) -> Problem {
    stube_sdk::database::note(&error);
    Problem::core(CoreProblem::Internal)
}

impl Books {
    /// Authorize discovery, reads and writes with the same membership check.
    ///
    /// # Errors
    /// Denies guests without a private book, non-members and missing scopes, and propagates
    /// database or authorization failures.
    pub async fn open(
        ctx: &ModuleCtx,
        principal: &Principal,
        write: bool,
    ) -> Result<Self, Problem> {
        Self::holding(ctx, principal, write, false).await
    }

    /// [`Self::open`] for a write that changes who has access. One of these runs at a time in a
    /// household.
    pub(crate) async fn alone(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        Self::holding(ctx, principal, true, true).await
    }

    async fn holding(
        ctx: &ModuleCtx,
        principal: &Principal,
        write: bool,
        alone: bool,
    ) -> Result<Self, Problem> {
        let caller = principal.account_id().map(|account| account.uuid());
        let caller = caller.ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        if !matches!(principal.kind(), PrincipalKind::User | PrincipalKind::Agent)
            || !principal.scopes().has(if write {
                "contacts:write"
            } else {
                "contacts:read"
            })
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let scope = TxScope::from_principal(principal)?;
        let mut tx = ctx.begin(&scope).await?;
        let permission = if write { "edit" } else { "view" };
        let opened = COLLECTIONS
            .open(ctx, &mut tx, principal, permission)
            .await?;
        if opened.shared.is_none() && opened.private.is_none() {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        if alone {
            ctx.authz()?.write(&mut tx, principal, &[], &[]).await?;
        }
        if write {
            hold_access(ctx, &mut tx, principal).await?;
        }
        let read = principal.scopes().has("contacts:read");
        let edits = principal.scopes().has("contacts:write");
        let added = ADDED.open(ctx, &mut tx, principal, (read, edits)).await?;
        let place = |kind| move |id| Place::new(id, kind);
        Ok(Self {
            tx,
            shared: opened.shared.map(place(ContactBookKind::Shared)),
            private: opened.private.map(place(ContactBookKind::Private)),
            added,
            ctx: ctx.clone(),
            caller,
            read,
            edits,
            write,
        })
    }

    /// Refuse a caller who may write but not read, before an answer tells what is saved.
    ///
    /// # Errors
    /// Denies a caller without `contacts:read`.
    pub fn readable(&self) -> Result<(), Problem> {
        if self.read {
            return Ok(());
        }
        Err(Problem::core(CoreProblem::Forbidden))
    }

    /// Asks again for one address book what the caller may do now. The role in a principal is
    /// from the start of the request, which can be minutes ago when a file travels.
    ///
    /// # Errors
    /// Answers like for an unknown book when the caller has lost it, and refuses who can still
    /// see it.
    pub(crate) async fn still(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
        place: Place,
        permission: &str,
    ) -> Result<(), Problem> {
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let (authz, object) = (ctx.authz()?, [place.object()]);
        let mut held = async |permission| {
            let held = authz.check_batch_as(&mut self.tx, account, permission, &object);
            Ok::<_, Problem>(held.await? == [true])
        };
        if held(permission).await? {
            return Ok(());
        }
        let sees = held("view").await?;
        Err(Problem::core(if sees {
            CoreProblem::Forbidden
        } else {
            CoreProblem::NotFound
        }))
    }

    /// Fetch the current validator and unchanged vCard.
    ///
    /// # Errors
    /// Returns an internal problem on database failure.
    pub async fn get(
        &mut self,
        place: Place,
        href: &str,
    ) -> Result<Option<(Uuid, String)>, Problem> {
        sqlx::query_as(
            "SELECT etag, payload FROM cards
             WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $3",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// Insert a new resource without overwriting an existing card.
    ///
    /// # Errors
    /// Fails the create condition for an occupied path, or conflicts on a duplicate UID.
    pub async fn create(
        &mut self,
        place: Place,
        href: &str,
        card: &Card<'_>,
    ) -> Result<Uuid, Problem> {
        // A new phone must always be able to enumerate the entire book.
        self.lock(place).await?;
        let household = self.tx.household().uuid();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM cards
             WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2",
        )
        .bind(household)
        .bind(place.column())
        .fetch_one(self.tx.conn())
        .await
        .map_err(database_error)?;
        if count >= MOST_CARDS {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        let etag = Uuid::now_v7();
        let id = Uuid::now_v7();
        let revision: Option<i64> = sqlx::query_scalar(
            "INSERT INTO cards (household_id,href,uid,etag,payload,summary,book_id,id,birthday,revision)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,core.next_version(0)) ON CONFLICT DO NOTHING
             RETURNING revision",
        )
        .bind(household)
        .bind(href)
        .bind(card.uid())
        .bind(etag)
        .bind(card.source())
        .bind(summaries::of(card))
        .bind(place.column())
        .bind(id)
        .bind(birthdays::of(card))
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        if let Some(revision) = revision {
            kept::returned(&mut self.tx, place, card.uid(), card.source()).await?;
            self.found(place, (id, revision, etag), Words::of(card))
                .await?;
            Ok(etag)
        } else if self.get(place, href).await?.is_some() {
            Err(failed())
        } else {
            Err(Problem::core(CoreProblem::Conflict))
        }
    }

    /// Lock the book and the card at `href` for an unconditional write.
    ///
    /// # Errors
    /// Returns an internal problem on database failure.
    pub(crate) async fn lock_card(
        &mut self,
        place: Place,
        href: &str,
    ) -> Result<Option<LockedCard>, Problem> {
        self.lock(place).await?;
        sqlx::query_as(
            "SELECT id,etag,uid,payload,summary,revision FROM cards
             WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $3
             FOR UPDATE",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// The text of the contact in `source` as it was last deleted from this book, if the caller
    /// could restore it.
    ///
    /// # Errors
    /// Fails on a database error.
    pub(crate) async fn last_deleted(
        &mut self,
        place: Place,
        source: &str,
    ) -> Result<Option<String>, Problem> {
        match Card::parse(source) {
            Some(card) => kept::last_deleted(&mut self.tx, place, self.caller, card.uid()).await,
            None => Ok(None),
        }
    }

    /// Replace the locked card, keeping the version that was there as a replaced version.
    ///
    /// # Errors
    /// Refuses a changed UID, or fails on a database or keeping error.
    pub(crate) async fn replace_over(
        &mut self,
        place: Place,
        href: &str,
        current: LockedCard,
        card: &Card<'_>,
    ) -> Result<Uuid, Problem> {
        if current.uid != card.uid() {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let LockedCard {
            id,
            etag,
            uid,
            payload,
            summary,
            revision,
        } = current;
        kept::keep(
            &self.ctx,
            &mut self.tx,
            place,
            Reason::Replaced,
            DeletedCard {
                id,
                href: href.to_owned(),
                uid,
                payload,
                summary,
                revision,
            },
        )
        .await?;
        self.replace(place, href, etag, card).await
    }

    /// Replace the current representation while retaining its identity.
    ///
    /// # Errors
    /// Fails on a stale validator, changed UID or database error.
    pub async fn replace(
        &mut self,
        place: Place,
        href: &str,
        expected: Uuid,
        card: &Card<'_>,
    ) -> Result<Uuid, Problem> {
        let etag = Uuid::now_v7();
        let written: Option<(Uuid, i64)> = sqlx::query_as(
            "UPDATE cards SET etag=$1,payload=$2,summary=$7,birthday=$10,id=coalesce(id,$9),
                    revision=core.next_version(revision)
             WHERE household_id=$3 AND href=$4 AND etag=$5 AND uid=$6
               AND book_id IS NOT DISTINCT FROM $8
             RETURNING id,revision",
        )
        .bind(etag)
        .bind(card.source())
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(expected)
        .bind(card.uid())
        .bind(summaries::of(card))
        .bind(place.column())
        .bind(Uuid::now_v7())
        .bind(birthdays::of(card))
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        if let Some((id, revision)) = written {
            self.found(place, (id, revision, etag), Words::of(card))
                .await?;
            Ok(etag)
        } else if self
            .get(place, href)
            .await?
            .is_some_and(|(tag, _)| tag == expected)
        {
            Err(Problem::core(CoreProblem::Conflict))
        } else {
            Err(failed())
        }
    }

    /// Remove exactly the version the caller saw and keep it for 30 days.
    ///
    /// # Errors
    /// Fails on an absent or stale card, a database error, or a failure to keep the contact.
    pub async fn delete(
        &mut self,
        place: Place,
        href: &str,
        expected: Uuid,
    ) -> Result<(), Problem> {
        let deleted = self
            .remove_card(place, href, expected)
            .await?
            .ok_or_else(failed)?;
        let (id, revision) =
            kept::keep(&self.ctx, &mut self.tx, place, Reason::Deleted, deleted).await?;
        self.lost_card(id, revision).await
    }

    /// Delete what is at `href` without a condition, keeping it as deleted.
    /// Returns `false` when nothing was there.
    ///
    /// # Errors
    /// Fails on a database error or a failure to keep the contact.
    pub(crate) async fn delete_without_condition(
        &mut self,
        place: Place,
        href: &str,
    ) -> Result<bool, Problem> {
        self.lock(place).await?;
        let etag: Option<Uuid> = sqlx::query_scalar(
            "SELECT etag FROM cards
             WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $3
             FOR UPDATE",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        let Some(etag) = etag else {
            return Ok(false);
        };
        self.delete(place, href, etag).await?;
        Ok(true)
    }

    /// Remove the old book's copy of a contact that a move just created in another book.
    /// Nothing is kept, because the contact is still there.
    ///
    /// # Errors
    /// Fails on an absent or stale card or database error.
    pub(crate) async fn delete_moved(
        &mut self,
        place: Place,
        href: &str,
        expected: Uuid,
    ) -> Result<(), Problem> {
        let deleted = self
            .remove_card(place, href, expected)
            .await?
            .ok_or_else(failed)?;
        self.lost_card(deleted.id, deleted.revision).await
    }

    async fn remove_card(
        &mut self,
        place: Place,
        href: &str,
        expected: Uuid,
    ) -> Result<Option<DeletedCard>, Problem> {
        let deleted: Option<DeletedRow> = sqlx::query_as(
            "DELETE FROM cards WHERE household_id=$1 AND href=$2 AND etag=$3
                   AND book_id IS NOT DISTINCT FROM $4
                 RETURNING href,uid,payload,summary,id,core.next_version(revision)",
        )
        .bind(self.tx.household().uuid())
        .bind(href)
        .bind(expected)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        Ok(
            deleted.map(|(href, uid, payload, summary, id, revision)| DeletedCard {
                id,
                href,
                uid,
                payload,
                summary,
                revision,
            }),
        )
    }

    async fn lost_card(&mut self, id: Option<Uuid>, revision: i64) -> Result<(), Problem> {
        match id {
            Some(id) => self.lost(id, revision).await,
            // Search has never seen it.
            None => Ok(()),
        }
    }

    /// Finish the request and persist any changes.
    ///
    /// # Errors
    /// Propagates commit failures, including a disabled module.
    pub async fn commit(self) -> Result<(), Problem> {
        self.tx.commit().await
    }
}

impl Books {
    /// Lets one transaction at a time count a book and add to it.
    pub(crate) async fn lock(&mut self, place: Place) -> Result<(), Problem> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("contacts:book:{}", place.id()))
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        Ok(())
    }

    pub(crate) async fn href_for_uid(
        &mut self,
        place: Place,
        uid: &str,
    ) -> Result<Option<String>, Problem> {
        sqlx::query_scalar(
            "SELECT href FROM cards
             WHERE household_id=$1 AND uid=$2 AND book_id IS NOT DISTINCT FROM $3",
        )
        .bind(self.tx.household().uuid())
        .bind(uid)
        .bind(place.column())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)
    }

    /// Changes with every name and `ETag` in a book. The account goes in, so that two people
    /// cannot compare what they see.
    pub(crate) async fn ctag(
        &mut self,
        place: Place,
        account: Option<AccountId>,
    ) -> Result<String, Problem> {
        sqlx::query_scalar(
            "SELECT encode(sha256(convert_to(concat($3::text,
                    string_agg(etag::text || href, E'\\n' ORDER BY href)),'UTF8')),'hex')
             FROM cards WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(account.map(|account| account.to_string()))
        .fetch_one(self.tx.conn())
        .await
        .map_err(database_error)
    }

    pub(crate) async fn listing(&mut self, place: Place) -> Result<Vec<(String, Uuid)>, Problem> {
        sqlx::query_as(
            "SELECT href,etag FROM cards
             WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
             ORDER BY href LIMIT $3",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(MOST_CARDS + 1)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)
    }
}
