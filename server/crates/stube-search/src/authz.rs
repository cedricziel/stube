use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, Instant};

use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::{HouseholdTx, Principal, Problem};
use uuid::Uuid;

use crate::query::Candidate;

/// Lists visible typed objects when the caller's set fits the pre-filter threshold.
/// `None` means the caller must use post-filtering.
pub(crate) async fn visible_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permissions: &BTreeMap<String, String>,
    types: &[String],
    prefilter_limit: u32,
) -> Result<Option<Vec<(String, Uuid)>>, Problem> {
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
                // The module's full object count is unknown, so indexed rows cannot prove
                // that the visible set fits the pre-filter threshold.
                return Ok(None);
            }
            for id in page.items {
                let object = (type_name.clone(), id);
                if unique.insert(object.clone()) {
                    visible.push(object);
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
/// padding the post-filter response to the configured floor. A candidate of a source in
/// `audiences` came through the audience condition and has no rule of its own to check.
pub(crate) async fn authorize_candidates(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permissions: &BTreeMap<String, String>,
    audiences: &BTreeMap<String, Vec<String>>,
    lists: &[Vec<Candidate>],
    response_floor: Duration,
) -> Result<Vec<Vec<Candidate>>, Problem> {
    let started = Instant::now();
    let mut visible: Vec<Vec<Option<Candidate>>> =
        lists.iter().map(|list| vec![None; list.len()]).collect();
    let mut by_type = BTreeMap::<String, BTreeMap<Uuid, Vec<(usize, usize)>>>::new();
    for (list_index, list) in lists.iter().enumerate() {
        for (candidate_index, candidate) in list.iter().enumerate() {
            if !permissions.contains_key(&candidate.kind) {
                continue;
            }
            if audiences.contains_key(&candidate.kind) {
                visible[list_index][candidate_index] = Some(candidate.clone());
            } else {
                by_type
                    .entry(candidate.kind.clone())
                    .or_default()
                    .entry(candidate.object_id)
                    .or_default()
                    .push((list_index, candidate_index));
            }
        }
    }
    for (type_name, candidates) in by_type {
        let permission = &permissions[&type_name];
        let candidates: Vec<_> = candidates.into_iter().collect();
        for batch in candidates.chunks(MAX_BATCH) {
            let objects: Vec<_> = batch
                .iter()
                .map(|(id, _)| ObjectRef::new(type_name.clone(), *id))
                .collect();
            let grants = authz
                .check_batch(tx, principal, permission, &objects)
                .await
                .map_err(Problem::from)?;
            for ((_, slots), granted) in batch.iter().zip(grants) {
                if granted {
                    for (list_index, candidate_index) in slots {
                        visible[*list_index][*candidate_index] =
                            Some(lists[*list_index][*candidate_index].clone());
                    }
                }
            }
        }
    }
    #[cfg(test)]
    crate::testing::record_timing(crate::testing::TimingEvent::Pad);
    if let Some(remaining) = response_floor.checked_sub(started.elapsed()) {
        tokio::time::sleep(remaining).await;
    }
    Ok(visible
        .into_iter()
        .map(|list| list.into_iter().flatten().collect())
        .collect())
}

/// Checks one browse batch without applying the response-time floor. The caller can
/// fetch further keyset batches before padding the completed response once.
pub(crate) async fn authorize_batch(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permissions: &BTreeMap<String, String>,
    audiences: &BTreeMap<String, Vec<String>>,
    candidates: &[Candidate],
) -> Result<Vec<Candidate>, Problem> {
    let mut visible = BTreeSet::new();
    let mut by_type = BTreeMap::<String, BTreeSet<Uuid>>::new();
    for candidate in candidates {
        if !permissions.contains_key(&candidate.kind) {
            continue;
        }
        if audiences.contains_key(&candidate.kind) {
            visible.insert((candidate.kind.clone(), candidate.object_id));
        } else {
            by_type
                .entry(candidate.kind.clone())
                .or_default()
                .insert(candidate.object_id);
        }
    }
    for (type_name, ids) in by_type {
        let permission = &permissions[&type_name];
        let objects: Vec<_> = ids
            .iter()
            .map(|id| ObjectRef::new(type_name.clone(), *id))
            .collect();
        for batch in objects.chunks(MAX_BATCH) {
            let grants = authz
                .check_batch(tx, principal, permission, batch)
                .await
                .map_err(Problem::from)?;
            visible.extend(
                batch
                    .iter()
                    .zip(&grants)
                    .filter(|(_, granted)| **granted)
                    .map(|(object, _)| (type_name.clone(), object.id)),
            );
        }
    }
    Ok(candidates
        .iter()
        .filter(|candidate| visible.contains(&(candidate.kind.clone(), candidate.object_id)))
        .cloned()
        .collect())
}

/// Keeps only candidates whose complete typed ID appears in a pre-authorized list, and those
/// of a source in `audiences`, which came through the audience condition.
pub(crate) fn retain_prefiltered_candidates(
    lists: Vec<Vec<Candidate>>,
    visible: &[(String, Uuid)],
    audiences: &BTreeMap<String, Vec<String>>,
) -> Vec<Vec<Candidate>> {
    let visible: BTreeSet<_> = visible.iter().cloned().collect();
    lists
        .into_iter()
        .map(|list| {
            list.into_iter()
                .filter(|candidate| {
                    audiences.contains_key(&candidate.kind)
                        || visible.contains(&(candidate.kind.clone(), candidate.object_id))
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::ListedObjects;
    use stube_sdk::{HouseholdTx, Principal, PrincipalKind, Scopes, TxScope, TxSource};
    use time::OffsetDateTime;
    use uuid::Uuid;

    use crate::query::Candidate;
    use crate::testing::Grants;

    use super::{authorize_candidates, retain_prefiltered_candidates};

    pub(crate) async fn transaction() -> (TestDb, HouseholdTx, Principal) {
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
        candidate_of("photos/photo", id)
    }

    fn candidate_of(kind: &str, id: u128) -> Candidate {
        Candidate {
            object_id: Uuid::from_u128(id),
            kind: kind.to_owned(),
            updated_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        }
    }

    fn permissions() -> BTreeMap<String, String> {
        BTreeMap::from([("photos/photo".to_owned(), "view".to_owned())])
    }

    #[test]
    fn prefilter_keeps_the_complete_typed_id() {
        let id = Uuid::from_u128(42);
        let candidates = vec![vec![
            candidate_of("files/file", 42),
            candidate_of("photos/photo", 42),
        ]];

        let filtered = retain_prefiltered_candidates(
            candidates,
            &[("photos/photo".to_owned(), id)],
            &BTreeMap::new(),
        );

        assert_eq!(filtered[0].len(), 1);
        assert_eq!(filtered[0][0].kind, "photos/photo");
    }

    fn filter_by_objects(
        lists: &[Vec<Candidate>],
        visible: &[(String, Uuid)],
    ) -> Vec<Vec<Candidate>> {
        lists
            .iter()
            .map(|list| {
                list.iter()
                    .filter(|candidate| {
                        visible.contains(&(candidate.kind.clone(), candidate.object_id))
                    })
                    .cloned()
                    .collect()
            })
            .collect()
    }

    async fn authorize(
        tx: &mut HouseholdTx,
        authz: &Grants,
        principal: &Principal,
        lists: &[Vec<Candidate>],
    ) -> Vec<Vec<Candidate>> {
        authorize_candidates(
            tx,
            authz,
            principal,
            &permissions(),
            &BTreeMap::new(),
            lists,
            Duration::ZERO,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn prefilter_switches_after_crossing_threshold() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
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
    async fn prefilter_paginates_and_narrows_types_under_threshold() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
        authz.listings([
            ListedObjects::page(
                vec![Uuid::from_u128(10), Uuid::from_u128(10)],
                Some("next".to_owned()),
            ),
            ListedObjects::page(vec![Uuid::from_u128(11)], None),
        ]);
        let permissions = BTreeMap::from([
            ("notes/note".to_owned(), "view".to_owned()),
            ("photos/photo".to_owned(), "view".to_owned()),
        ]);

        let visible = super::visible_ids(
            &mut tx,
            &authz,
            &principal,
            &permissions,
            &["photos/photo".to_owned()],
            2,
        )
        .await
        .unwrap();

        assert_eq!(
            visible.unwrap(),
            [
                ("photos/photo".to_owned(), Uuid::from_u128(10)),
                ("photos/photo".to_owned(), Uuid::from_u128(11))
            ]
        );
        assert_eq!(
            authz.list_calls(),
            [
                ("photos/photo".to_owned(), None),
                ("photos/photo".to_owned(), Some("next".to_owned()))
            ]
        );
    }

    #[tokio::test]
    async fn prefilter_uses_post_filter_for_unbounded_all_object_grants() {
        let (_db, mut tx, principal) = transaction().await;
        let id = Uuid::from_u128(14);
        sqlx::query(
            "INSERT INTO core.search_documents \
             (household_id, object_id, kind, revision, title, body, lang, facets, \
              created_at, updated_at, generation, tsv) \
             VALUES ($1, $2, 'photos/photo', 1, 'Photo', '', 'simple', '{}', \
                     now(), now(), 1, to_tsvector('simple', 'Photo'))",
        )
        .bind(tx.household())
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
        let authz = Grants::default();
        authz.listing(ListedObjects::all());

        let visible = super::visible_ids(&mut tx, &authz, &principal, &permissions(), &[], 2)
            .await
            .unwrap();

        assert!(visible.is_none());
    }

    #[tokio::test]
    async fn prefilter_does_not_transfer_visibility_across_types() {
        let (_db, mut tx, principal) = transaction().await;
        let id = Uuid::from_u128(15);
        let authz = Grants::default();
        authz.listings([
            ListedObjects::page(vec![id], None),
            ListedObjects::page(Vec::new(), None),
        ]);
        let permissions = BTreeMap::from([
            ("notes/note".to_owned(), "view".to_owned()),
            ("photos/photo".to_owned(), "view".to_owned()),
        ]);
        let candidates = vec![vec![candidate_of("notes/note", 15), candidate(15)]];

        let visible_objects = super::visible_ids(&mut tx, &authz, &principal, &permissions, &[], 2)
            .await
            .unwrap()
            .unwrap();
        let filtered = filter_by_objects(&candidates, &visible_objects);

        assert_eq!(filtered, [vec![candidate_of("notes/note", 15)]]);
    }

    #[tokio::test]
    async fn hidden_document_not_returned() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
        authz.grant(Uuid::from_u128(2), true);
        let lists = vec![vec![candidate(1), candidate(2)]];

        let visible = authorize(&mut tx, &authz, &principal, &lists).await;

        assert_eq!(visible[0], [candidate(2)]);
    }

    #[tokio::test]
    async fn revoked_share_hides_document_without_resubmit() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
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
    async fn hidden_matches_do_not_reorder_visible_results() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
        for id in [2, 3, 5, 6] {
            authz.grant(Uuid::from_u128(id), true);
        }
        authz.listing(ListedObjects::page(
            [2_u128, 3, 5, 6].map(Uuid::from_u128).to_vec(),
            None,
        ));
        let lists = vec![
            vec![candidate(1), candidate(2), candidate(3)],
            vec![candidate(2), candidate(4), candidate(5), candidate(6)],
        ];

        let visible_objects =
            super::visible_ids(&mut tx, &authz, &principal, &permissions(), &[], 4)
                .await
                .unwrap()
                .unwrap();
        let prefiltered = filter_by_objects(&lists, &visible_objects);
        let visible = authorize(&mut tx, &authz, &principal, &lists).await;

        assert_eq!(visible[0], [candidate(2), candidate(3)]);
        assert_eq!(visible[1], [candidate(2), candidate(5), candidate(6)]);
        assert_eq!(prefiltered, visible);
        assert_eq!(authz.checked(), 6);
    }

    #[tokio::test]
    async fn empty_scoped_map_blocks_both_filter_modes() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
        authz.grant(Uuid::from_u128(1), true);
        let empty = BTreeMap::new();
        let lists = vec![vec![candidate(1)]];

        let prefiltered = super::visible_ids(&mut tx, &authz, &principal, &empty, &[], 2)
            .await
            .unwrap();
        let postfiltered = authorize_candidates(
            &mut tx,
            &authz,
            &principal,
            &empty,
            &BTreeMap::new(),
            &lists,
            Duration::ZERO,
        )
        .await
        .unwrap();

        assert_eq!(prefiltered, Some(Vec::new()));
        assert_eq!(postfiltered, [Vec::new()]);
        assert_eq!(authz.checked(), 0);
        assert_eq!(authz.list_calls().len(), 0);
    }

    #[tokio::test]
    async fn post_filter_checks_whole_window() {
        let (_db, mut tx, principal) = transaction().await;
        let authz = Grants::default();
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
        let authz = Grants::default();
        let started = std::time::Instant::now();

        authorize_candidates(
            &mut tx,
            &authz,
            &principal,
            &permissions(),
            &BTreeMap::new(),
            &[],
            Duration::from_millis(25),
        )
        .await
        .unwrap();

        assert!(started.elapsed() >= Duration::from_millis(25));
    }
}
