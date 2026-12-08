use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::{HouseholdTx, Principal, Problem};
use uuid::Uuid;

use crate::query::Candidate;

/// Lists visible object ids when the caller's visible set fits the configured pre-filter
/// threshold. `None` means the caller crossed the threshold and must use post-filtering.
pub(crate) async fn visible_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permissions: &BTreeMap<String, String>,
    types: &[String],
    prefilter_limit: u32,
) -> Result<Option<Vec<Uuid>>, Problem> {
    let mut visible = Vec::new();
    let mut unique = HashSet::new();
    for (type_name, permission) in permissions {
        if !types.is_empty() && !types.contains(type_name) {
            continue;
        }
        let mut cursor = None;
        loop {
            let page = authz
                .list_objects(
                    tx,
                    principal,
                    permission,
                    type_name,
                    cursor.as_deref(),
                    1_000,
                )
                .await
                .map_err(Problem::from)?;
            if page.all_objects {
                let seen = u32::try_from(visible.len()).unwrap_or(u32::MAX);
                let fetch = prefilter_limit.saturating_sub(seen).saturating_add(1);
                let ids: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT object_id FROM core.search_documents \
                     WHERE household_id = $1 AND kind = $2 \
                     ORDER BY object_id LIMIT $3",
                )
                .bind(tx.household())
                .bind(type_name)
                .bind(i64::from(fetch))
                .fetch_all(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
                for id in ids {
                    if unique.insert(id) {
                        visible.push(id);
                    }
                }
                if visible.len() > usize::try_from(prefilter_limit).unwrap_or(usize::MAX) {
                    return Ok(None);
                }
                break;
            }
            for id in page.items {
                if unique.insert(id) {
                    visible.push(id);
                }
            }
            if visible.len() > usize::try_from(prefilter_limit).unwrap_or(usize::MAX) {
                return Ok(None);
            }
            let Some(next) = page.next_cursor else {
                break;
            };
            cursor = Some(next);
        }
    }
    Ok(Some(visible))
}

/// Filters each ranked candidate list in place order, checking every candidate and
/// padding the post-filter response to the configured floor.
pub(crate) async fn authorize_candidates(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permissions: &BTreeMap<String, String>,
    lists: &[Vec<Candidate>],
    response_floor: Duration,
) -> Result<Vec<Vec<Candidate>>, Problem> {
    let started = Instant::now();
    let mut visible: Vec<Vec<Option<Candidate>>> =
        lists.iter().map(|list| vec![None; list.len()]).collect();
    let mut by_type = BTreeMap::<String, Vec<(usize, usize, Uuid)>>::new();
    for (list_index, list) in lists.iter().enumerate() {
        for (candidate_index, candidate) in list.iter().enumerate() {
            if permissions.contains_key(&candidate.kind) {
                by_type.entry(candidate.kind.clone()).or_default().push((
                    list_index,
                    candidate_index,
                    candidate.object_id,
                ));
            }
        }
    }
    for (type_name, candidates) in by_type {
        let permission = &permissions[&type_name];
        for batch in candidates.chunks(MAX_BATCH) {
            let objects: Vec<_> = batch
                .iter()
                .map(|(_, _, id)| ObjectRef::new(type_name.clone(), *id))
                .collect();
            let grants = authz
                .check_batch(tx, principal, permission, &objects)
                .await
                .map_err(Problem::from)?;
            for ((list_index, candidate_index, _), granted) in batch.iter().zip(grants) {
                if granted {
                    visible[*list_index][*candidate_index] =
                        Some(lists[*list_index][*candidate_index].clone());
                }
            }
        }
    }
    if let Some(remaining) = response_floor.checked_sub(started.elapsed()) {
        tokio::time::sleep(remaining).await;
    }
    Ok(visible
        .into_iter()
        .map(|list| list.into_iter().flatten().collect())
        .collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, atomic::AtomicUsize};
    use std::time::Duration;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{
        Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
    };
    use stube_sdk::{BoxFuture, HouseholdTx, Principal, PrincipalKind, Scopes, TxScope, TxSource};
    use time::OffsetDateTime;
    use uuid::Uuid;

    use crate::query::Candidate;

    use super::authorize_candidates;

    #[derive(Default)]
    struct StubAuthz {
        grants: Mutex<BTreeMap<Uuid, bool>>,
        listing: Mutex<Option<ListedObjects>>,
        checked: AtomicUsize,
        batch_sizes: Mutex<Vec<usize>>,
    }

    impl StubAuthz {
        fn grant(&self, id: Uuid, allowed: bool) {
            self.grants.lock().unwrap().insert(id, allowed);
        }

        fn listing(&self, listed: ListedObjects) {
            *self.listing.lock().unwrap() = Some(listed);
        }

        fn checked(&self) -> usize {
            self.checked.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn batch_sizes(&self) -> Vec<usize> {
            self.batch_sizes.lock().unwrap().clone()
        }
    }

    fn unsupported<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, AuthzError>> {
        Box::pin(async { Err(AuthzError::Forbidden) })
    }

    impl Authz for StubAuthz {
        fn check<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<bool, AuthzError>> {
            unsupported()
        }

        fn check_batch<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            objects: &'a [ObjectRef],
        ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
            Box::pin(async move {
                self.checked
                    .fetch_add(objects.len(), std::sync::atomic::Ordering::SeqCst);
                self.batch_sizes.lock().unwrap().push(objects.len());
                let grants = self.grants.lock().unwrap();
                Ok(objects
                    .iter()
                    .map(|object| grants.get(&object.id).copied().unwrap_or(false))
                    .collect())
            })
        }

        fn access<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<Access, AuthzError>> {
            unsupported()
        }

        fn list_objects<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: u16,
        ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
            let page = self.listing.lock().unwrap().take().unwrap_or_default();
            Box::pin(async move { Ok(page) })
        }

        fn list_subjects<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a ObjectRef,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
            unsupported()
        }

        fn write<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a [TupleWrite],
            _: &'a [TupleKey],
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            unsupported()
        }

        fn remove_object<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            unsupported()
        }

        fn acl_epoch<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<u64, AuthzError>> {
            unsupported()
        }
    }

    async fn transaction() -> (TestDb, HouseholdTx, Principal) {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[stube_db::core_migrations(), crate::migrations()],
        )
        .await
        .unwrap();
        let household = Households::new(test_db.db().clone())
            .create("home")
            .await
            .unwrap()
            .id;
        let tx = ModuleTxSource::core(test_db.db().clone())
            .begin(&TxScope::for_job(household, "search-authz-test"))
            .await
            .unwrap();
        let principal = Principal::mint(
            PrincipalKind::User,
            stube_sdk::Jti::new("search-authz-test"),
            Scopes::default(),
        )
        .with_household_id(household);
        (test_db, tx, principal)
    }

    fn candidate(id: u128) -> Candidate {
        Candidate {
            object_id: Uuid::from_u128(id),
            kind: "photos/photo".to_owned(),
            updated_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        }
    }

    fn permissions() -> BTreeMap<String, String> {
        BTreeMap::from([("photos/photo".to_owned(), "view".to_owned())])
    }

    async fn authorize(
        tx: &mut HouseholdTx,
        authz: &StubAuthz,
        principal: &Principal,
        lists: &[Vec<Candidate>],
    ) -> Vec<Vec<Candidate>> {
        authorize_candidates(tx, authz, principal, &permissions(), lists, Duration::ZERO)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn prefilter_switches_after_crossing_threshold() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        authz.listing(ListedObjects::page(
            vec![Uuid::from_u128(10), Uuid::from_u128(11)],
            None,
        ));

        let visible = super::visible_ids(&mut tx, &authz, &principal, &permissions(), &[], 1)
            .await
            .unwrap();

        assert!(visible.is_none());
    }

    #[tokio::test]
    async fn hidden_document_not_returned() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        authz.grant(Uuid::from_u128(2), true);
        let lists = vec![vec![candidate(1), candidate(2)]];

        let visible = authorize(&mut tx, &authz, &principal, &lists).await;

        assert_eq!(visible[0], [candidate(2)]);
    }

    #[tokio::test]
    async fn revoked_share_hides_document_without_resubmit() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        let document = candidate(3);
        let lists = vec![vec![document.clone()]];
        authz.grant(document.object_id, true);
        let before = authorize(&mut tx, &authz, &principal, &lists).await;
        assert_eq!(before[0].len(), 1);
        assert_eq!(before[0][0].object_id, document.object_id);

        authz.grant(document.object_id, false);
        let after = authorize(&mut tx, &authz, &principal, &lists).await;

        assert_eq!(after[0].len(), 0);
    }

    #[tokio::test]
    async fn hidden_matches_do_not_reorder_visible_results_in_both_modes() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        for id in [2, 3, 5, 6] {
            authz.grant(Uuid::from_u128(id), true);
        }
        let lists = vec![
            vec![candidate(1), candidate(2), candidate(3)],
            vec![candidate(4), candidate(5), candidate(6)],
        ];

        let visible = authorize(&mut tx, &authz, &principal, &lists).await;

        assert_eq!(visible[0], [candidate(2), candidate(3)]);
        assert_eq!(visible[1], [candidate(5), candidate(6)]);
        assert_eq!(authz.checked(), 6);
    }

    #[tokio::test]
    async fn post_filter_checks_whole_window() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        authz.grant(Uuid::from_u128(1_500), true);
        let candidates = (1_u128..=1_500).map(candidate).collect();

        let visible = authorize(&mut tx, &authz, &principal, &[candidates]).await;

        assert_eq!(authz.checked(), 1_500);
        assert_eq!(authz.batch_sizes(), [1_000, 500]);
        assert_eq!(visible[0], [candidate(1_500)]);
    }

    #[tokio::test]
    async fn post_filter_response_meets_floor() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = StubAuthz::default();
        let started = std::time::Instant::now();

        authorize_candidates(
            &mut tx,
            &authz,
            &principal,
            &permissions(),
            &[],
            Duration::from_millis(25),
        )
        .await
        .unwrap();

        assert!(started.elapsed() >= Duration::from_millis(25));
    }
}
