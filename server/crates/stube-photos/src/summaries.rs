//! Search-only summaries of photo assets (online-search design, "Document and summary
//! contract"): a hit renders from the asset's current row, so a stale document of a trashed,
//! pending, failed or motion-part asset, or of an asset the caller hid, renders nothing.
//! Photos contributes no object resolver for assets, so no share link, activity entry or
//! other surface can render one through this.

use std::collections::HashSet;

use stube_sdk::authz::Authz;
use stube_sdk::db::sqlx;
use stube_sdk::principal::PrincipalKind;
use stube_sdk::scope::{Actor, HouseholdTx};
use stube_sdk::search::SearchSummaries;
use stube_sdk::{BoxFuture, GlobalId, ModuleCtx, ObjectSummary, Principal, Problem, TxScope};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::search::{ASSET_TYPE, ELIGIBLE, title_of};

pub(crate) struct AssetSummaries;

impl SearchSummaries for AssetSummaries {
    fn object_type(&self) -> &'static str {
        ASSET_TYPE
    }

    fn summaries<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let Some((principal, account)) = caller(scope) else {
                return Ok(Vec::new());
            };
            let mut tx = ctx.begin(scope).await?;
            let found = summaries_in(&mut tx, ctx.authz()?, principal, account, ids).await?;
            tx.commit().await?;
            Ok(found)
        })
    }
}

/// The account a search hit renders for: a signed-in member, never a link or an actor
/// without an account.
fn caller(scope: &TxScope) -> Option<(&Principal, Uuid)> {
    match scope.actor() {
        Actor::Principal(principal) if principal.kind() != PrincipalKind::Link => principal
            .account_id()
            .map(|account| (principal.as_ref(), account.uuid())),
        _ => None,
    }
}

/// The columns a summary is built from, and no others.
#[derive(sqlx::FromRow)]
struct SummaryRow {
    id: Uuid,
    file_name: String,
    description: Option<String>,
    media_type: String,
    updated_at: OffsetDateTime,
}

/// Summaries of those `ids` that are eligible now. A photo of which `account` hid any copy
/// has none, and neither has a copy whose older twin in the caller's library is found by the
/// same text: that one is the hit, so nothing that only one copy matches is lost.
async fn summaries_in(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    account: Uuid,
    ids: &[GlobalId],
) -> Result<Vec<ObjectSummary>, Problem> {
    let ids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
    let copies = crate::copies::copies_of(tx, authz, principal, &ids).await?;
    let every: Vec<Uuid> = copies.values().flatten().copied().collect();
    let hidden: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.asset_account_state \
          WHERE household_id = core.current_household() AND asset_id = ANY($1) \
            AND account_id = $2 AND hidden",
    )
    .bind(&every)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    let texts = crate::search::texts(tx, &every).await?;
    let shown: Vec<Uuid> = ids
        .iter()
        .copied()
        .filter(|id| {
            let copies = copies.get(id).map_or(&[][..], Vec::as_slice);
            !copies.iter().any(|copy| hidden.contains(copy))
                && !copies
                    .iter()
                    .any(|copy| copy < id && texts.get(copy) == texts.get(id))
        })
        .collect();
    let rows = sqlx::query_as::<_, SummaryRow>(sqlx::AssertSqlSafe(format!(
        "SELECT id, file_name, description, media_type, updated_at \
           FROM m_photos.assets \
          WHERE household_id = core.current_household() AND id = ANY($1) AND {ELIGIBLE}"
    )))
    .bind(shown)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    rows.into_iter().map(summary).collect()
}

fn summary(row: SummaryRow) -> Result<ObjectSummary, Problem> {
    let id = GlobalId::from_parts("photos", "asset", row.id)
        .map_err(|error| Problem::internal(&error))?;
    let title = title_of(row.description.as_deref(), &row.file_name);
    let deep_link = format!("/photos/asset/{id}");
    let mut summary =
        ObjectSummary::new(id, ASSET_TYPE, title, "photos", row.updated_at, deep_link);
    summary.mime = Some(row.media_type);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_authz::ModuleAuthz;
    use stube_sdk::principal::{Jti, Role, Scopes};
    use stube_sdk::{AccountId, HouseholdId, Principal};

    use super::*;
    use crate::http::tests::asset;
    use crate::search::tests::{New, READY, insert};
    use crate::test_support::{begin, engine, household, member, migrated};

    fn gid(id: Uuid) -> GlobalId {
        GlobalId::from_parts("photos", "asset", id).unwrap()
    }

    /// A member of the transaction's household with `account`, holding nothing.
    fn viewer(tx: &HouseholdTx, account: Uuid) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default())
            .with_account_id(AccountId::from_uuid(account).unwrap())
            .with_household_id(tx.household())
            .with_membership_role(Role::Member)
    }

    async fn found(tx: &mut HouseholdTx, who: &Principal, ids: &[GlobalId]) -> Vec<ObjectSummary> {
        let authz = ModuleAuthz::new(Arc::new(engine()), "photos");
        summaries_in(tx, &authz, who, who.account_id().unwrap().uuid(), ids)
            .await
            .unwrap()
    }

    async fn summarize(tx: &mut HouseholdTx, account: Uuid, ids: &[Uuid]) -> Vec<Uuid> {
        let ids: Vec<GlobalId> = ids.iter().copied().map(gid).collect();
        let who = viewer(tx, account);
        let found = found(tx, &who, &ids).await;
        let mut found: Vec<Uuid> = found.iter().map(|summary| summary.id.uuid()).collect();
        found.sort_unstable();
        found
    }

    /// An asset of `owner` with the content `byte` repeated, named `name`.
    async fn copy(tx: &mut HouseholdTx, owner: &Principal, byte: u8, name: &str) -> Uuid {
        let id = asset(tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = $2, file_name = $3 WHERE id = $1")
            .bind(id)
            .bind(vec![byte; 32])
            .bind(name)
            .execute(tx.conn())
            .await
            .unwrap();
        id
    }

    /// What `who` finds among `ids`, ascending.
    async fn hits(tx: &mut HouseholdTx, who: &Principal, ids: &[Uuid]) -> Vec<Uuid> {
        summarize(tx, who.account_id().unwrap().uuid(), ids).await
    }

    #[tokio::test]
    async fn a_twin_is_left_out() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let alice = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1, "beach.jpg").await;
        let second = copy(&mut tx, &alice, 1, "beach.jpg").await;

        assert_eq!(hits(&mut tx, &alice, &[first, second]).await, [first]);
        // A page holding only the newer copy drops it too: the older one has its own hit.
        assert_eq!(hits(&mut tx, &alice, &[second]).await, Vec::<Uuid>::new());

        hide(&mut tx, second, alice.account_id().unwrap().uuid()).await;
        assert_eq!(
            hits(&mut tx, &alice, &[first, second]).await,
            Vec::<Uuid>::new(),
            "hiding one copy hides the photo"
        );
    }

    #[tokio::test]
    async fn a_differently_named_copy_stays() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let alice = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let first = copy(&mut tx, &alice, 1, "beach.jpg").await;
        let renamed = copy(&mut tx, &alice, 1, "holiday.jpg").await;
        let other = copy(&mut tx, &alice, 2, "beach.jpg").await;

        let mut expected = vec![first, renamed, other];
        expected.sort_unstable();
        assert_eq!(
            hits(&mut tx, &alice, &[first, renamed, other]).await,
            expected
        );
    }

    #[tokio::test]
    async fn another_members_copy_changes_nothing() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let theirs = copy(&mut tx, &bob, 1, "beach.jpg").await;
        let mine = copy(&mut tx, &alice, 1, "beach.jpg").await;
        hide(&mut tx, theirs, alice.account_id().unwrap().uuid()).await;

        assert_eq!(hits(&mut tx, &alice, &[mine]).await, [mine]);
    }

    async fn hide(tx: &mut HouseholdTx, asset: Uuid, account: Uuid) {
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state \
             (household_id, asset_id, account_id, hidden) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(asset)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn summary_has_title_mime_icon_and_photos_deep_link() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let id = Uuid::now_v7();
        insert(&mut tx, id, &READY).await;
        let updated: OffsetDateTime =
            sqlx::query_scalar("SELECT updated_at FROM m_photos.assets WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();

        let who = viewer(&tx, Uuid::now_v7());
        let found = found(&mut tx, &who, &[gid(id)]).await;

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, gid(id));
        assert_eq!(found[0].r#type, "photos/asset");
        assert_eq!(found[0].title, "Beach day");
        assert_eq!(found[0].icon, "photos");
        assert_eq!(found[0].mime.as_deref(), Some("image/jpeg"));
        assert_eq!(found[0].updated_at, updated);
        assert_eq!(found[0].deep_link, format!("/photos/asset/{}", gid(id)));
        assert_eq!(found[0].subtitle, None);
        assert_eq!(found[0].web_url, None);
    }

    #[tokio::test]
    async fn omits_assets_the_caller_hid_but_not_other_accounts() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let id = Uuid::now_v7();
        insert(&mut tx, id, &READY).await;
        let (alice, bob) = (Uuid::now_v7(), Uuid::now_v7());
        hide(&mut tx, id, alice).await;

        assert_eq!(summarize(&mut tx, alice, &[id]).await, Vec::<Uuid>::new());
        assert_eq!(summarize(&mut tx, bob, &[id]).await, [id]);
    }

    #[tokio::test]
    async fn omits_trashed_pending_and_failed_assets_despite_a_stale_document() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let ids: Vec<Uuid> = (0..4).map(|_| Uuid::now_v7()).collect();
        insert(&mut tx, ids[0], &READY).await;
        insert(
            &mut tx,
            ids[1],
            &New {
                trashed: true,
                ..READY
            },
        )
        .await;
        insert(
            &mut tx,
            ids[2],
            &New {
                state: "pending",
                ..READY
            },
        )
        .await;
        insert(
            &mut tx,
            ids[3],
            &New {
                state: "failed",
                ..READY
            },
        )
        .await;

        assert_eq!(summarize(&mut tx, Uuid::now_v7(), &ids).await, [ids[0]]);
    }

    #[tokio::test]
    async fn omits_any_asset_with_motion_of_set() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (still, clip) = (Uuid::now_v7(), Uuid::now_v7());
        insert(&mut tx, still, &READY).await;
        let part = New {
            kind: "video",
            motion_of: Some(still),
            ..READY
        };
        insert(&mut tx, clip, &part).await;

        assert_eq!(
            summarize(&mut tx, Uuid::now_v7(), &[still, clip]).await,
            [still]
        );
    }

    #[tokio::test]
    async fn other_household_asset_is_not_summarized() {
        let db = migrated().await;
        let (home, other) = (
            household(db.db(), "home").await,
            household(db.db(), "other").await,
        );
        let id = Uuid::now_v7();
        let mut theirs = begin(db.db(), other).await;
        insert(&mut theirs, id, &READY).await;
        theirs.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;

        assert_eq!(
            summarize(&mut tx, Uuid::now_v7(), &[id]).await,
            Vec::<Uuid>::new()
        );
    }

    #[tokio::test]
    async fn summary_has_no_folder_path_location_or_source() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        // Neither the id in the link nor the timestamp should contain canary digits.
        let id = Uuid::from_u128(0x7000_8000_0000_0000_0000);
        insert(&mut tx, id, &READY).await;

        let who = viewer(&tx, Uuid::now_v7());
        let mut found = found(&mut tx, &who, &[gid(id)]).await;

        for summary in &mut found {
            summary.updated_at = OffsetDateTime::UNIX_EPOCH;
        }
        let text = format!("{found:?}");
        for canary in [
            "FolderCanary",
            "PlaceCanary",
            "SourceCanary",
            "abab",
            "48.1",
            "11.5",
        ] {
            assert!(!text.contains(canary), "{canary} in {text}");
        }
    }

    fn scope(kind: PrincipalKind, account: Option<AccountId>) -> TxScope {
        let principal = Principal::mint(kind, Jti::new("t"), Scopes::default())
            .with_household_id(HouseholdId::new());
        let principal = match account {
            Some(account) => principal.with_account_id(account),
            None => principal,
        };
        TxScope::from_principal(&principal).unwrap()
    }

    #[test]
    fn link_principal_gets_no_summary() {
        let account = AccountId::new();

        let rendered_for = |scope: &TxScope| caller(scope).map(|(_, account)| account);
        assert_eq!(
            rendered_for(&scope(PrincipalKind::User, Some(account))),
            Some(account.uuid())
        );
        assert_eq!(
            rendered_for(&scope(PrincipalKind::Link, Some(account))),
            None
        );
        assert_eq!(rendered_for(&scope(PrincipalKind::User, None)), None);
    }
}
