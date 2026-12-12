use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use stube_sdk::activity::{ActivityRecord, ActivityType, FeedPage, FeedQuery};
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::page::{Cursors, query_fingerprint};
use stube_sdk::{CoreProblem, GlobalId, Principal, Problem, TxScope, TxSource};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::SearchService;

const PAGE_SCAN_LIMIT: i64 = 20_000;

#[derive(Debug, Clone, FromRow)]
struct ActivityRow {
    id: Uuid,
    r#type: String,
    actor_kind: String,
    actor_id: Uuid,
    object_kind: String,
    object_id: Uuid,
    target_kind: Option<String>,
    target_id: Option<Uuid>,
    origin_kind: Option<String>,
    origin_id: Option<Uuid>,
    published: OffsetDateTime,
}

#[derive(Debug, Serialize, Deserialize)]
struct FeedCursor {
    published: String,
    id: String,
}

pub(crate) async fn feed(
    service: &SearchService,
    principal: &Principal,
    query: FeedQuery,
) -> Result<FeedPage, Problem> {
    if !principal.scopes().has("core:read") {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let cursors = service
        .activity_cursors()
        .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
    let fingerprint = query_fingerprint(&serde_json::json!({
        "object": query.object.as_ref().map(ToString::to_string),
    }))?;
    let after = open_cursor(cursors, principal, fingerprint, query.cursor.as_deref())?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = service.tx_source.begin(&scope).await?;
    let enabled = service.household_modules.enabled_set(household).await?;
    if let Some(object) = &query.object
        && (!module_can_read(principal, &enabled, object.module())
            || !object_is_visible(service, &mut tx, principal, object).await?)
    {
        return Err(Problem::core(CoreProblem::NotFound));
    }

    let rows = load_rows(
        &mut tx,
        household,
        after,
        query.object.as_ref(),
        PAGE_SCAN_LIMIT + 1,
    )
    .await?;
    let has_older_candidates = i64::try_from(rows.len()).unwrap_or(i64::MAX) > PAGE_SCAN_LIMIT;
    let scanned_rows = &rows[..rows
        .len()
        .min(usize::try_from(PAGE_SCAN_LIMIT).unwrap_or(usize::MAX))];
    let visible = filter_visible(service, &mut tx, principal, &enabled, scanned_rows).await?;
    let actor_names = account_names(&mut tx, household, &visible).await?;
    tx.commit().await?;

    let mut activities = visible
        .iter()
        .map(row_to_activity)
        .collect::<Result<Vec<_>, _>>()?;
    for activity in &mut activities {
        activity.actor_name = crate::render::activity_actor_name(&activity.actor, &actor_names);
    }
    let grouped = crate::aggregate::aggregate(activities);
    let limit = query.limit.unwrap_or(20).clamp(1, 100) as usize;
    let visible_groups_remain = grouped.len() > limit;
    let has_more = visible_groups_remain || has_older_candidates;
    let mut page: Vec<_> = grouped.into_iter().take(limit).collect();
    enrich_summaries(service, &scope, &mut page).await?;
    let next_cursor = if has_more {
        if visible_groups_remain {
            page.last().map(crate::aggregate::keyset)
        } else {
            scanned_rows.last().map(|row| (row.published, row.id))
        }
        .map(|keyset| seal_cursor(cursors, principal, fingerprint, keyset))
        .transpose()?
    } else {
        None
    };
    Ok(FeedPage::new(page, next_cursor))
}

fn open_cursor(
    cursors: &dyn Cursors,
    principal: &Principal,
    fingerprint: [u8; 32],
    token: Option<&str>,
) -> Result<Option<(OffsetDateTime, Uuid)>, Problem> {
    let Some(token) = token else {
        return Ok(None);
    };
    let value = cursors
        .open(principal, "activity", fingerprint, token)
        .map_err(|_| invalid_cursor())?;
    let cursor: FeedCursor = serde_json::from_value(value).map_err(|_| invalid_cursor())?;
    let published =
        OffsetDateTime::parse(&cursor.published, &Rfc3339).map_err(|_| invalid_cursor())?;
    let id = Uuid::parse_str(&cursor.id).map_err(|_| invalid_cursor())?;
    Ok(Some((published, id)))
}

fn seal_cursor(
    cursors: &dyn Cursors,
    principal: &Principal,
    fingerprint: [u8; 32],
    (published, id): (OffsetDateTime, Uuid),
) -> Result<String, Problem> {
    let published = published
        .format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))?;
    let value = serde_json::to_value(FeedCursor {
        published,
        id: id.to_string(),
    })
    .map_err(|error| Problem::internal(&error))?;
    cursors.seal(principal, "activity", fingerprint, &value)
}

fn invalid_cursor() -> Problem {
    Problem::module(
        "search",
        "invalid-cursor",
        http::StatusCode::BAD_REQUEST,
        "Invalid activity cursor",
    )
}

async fn load_rows(
    tx: &mut stube_sdk::HouseholdTx,
    household: stube_sdk::HouseholdId,
    after: Option<(OffsetDateTime, Uuid)>,
    object: Option<&GlobalId>,
    scan_limit: i64,
) -> Result<Vec<ActivityRow>, Problem> {
    let object_kind = object.map(id_kind);
    let object_id = object.map(GlobalId::uuid);
    sqlx::query_as::<_, ActivityRow>(
        "SELECT id, type, actor_kind, actor_id, object_kind, object_id, target_kind, \
                target_id, origin_kind, origin_id, published \
         FROM core.activities \
         WHERE household_id = $1 \
           AND ($2::timestamptz IS NULL OR (published, id) < ($2::timestamptz, $3::uuid)) \
           AND ($4::text IS NULL OR (object_kind = $4 AND object_id = $5) \
                OR (target_kind = $4 AND target_id = $5) \
                OR (origin_kind = $4 AND origin_id = $5)) \
         ORDER BY published DESC, id DESC LIMIT $6",
    )
    .bind(household)
    .bind(after.map(|(published, _)| published))
    .bind(after.map(|(_, id)| id))
    .bind(object_kind)
    .bind(object_id)
    .bind(scan_limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn object_is_visible(
    service: &SearchService,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    object: &GlobalId,
) -> Result<bool, Problem> {
    let objects = [ObjectRef::new(id_kind(object), object.uuid())];
    let answers = service
        .authz
        .check_batch(tx, principal, "view", &objects)
        .await
        .map_err(Problem::from)?;
    Ok(answers.first().copied().unwrap_or(false))
}

async fn filter_visible(
    service: &SearchService,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    enabled: &BTreeSet<String>,
    rows: &[ActivityRow],
) -> Result<Vec<ActivityRow>, Problem> {
    let mut row_refs = vec![Vec::<ObjectRef>::new(); rows.len()];
    for (index, row) in rows.iter().enumerate() {
        if !kind_module_can_read(principal, enabled, &row.object_kind)
            || row
                .target_kind
                .as_deref()
                .is_some_and(|kind| !kind_module_can_read(principal, enabled, kind))
            || row
                .origin_kind
                .as_deref()
                .is_some_and(|kind| !kind_module_can_read(principal, enabled, kind))
        {
            continue;
        }
        let refs = if row.r#type == "Delete" {
            let mut refs = match (&row.origin_kind, row.origin_id) {
                (Some(kind), Some(id)) => vec![ObjectRef::new(kind.clone(), id)],
                _ => Vec::new(),
            };
            if let (Some(kind), Some(id)) = (&row.target_kind, row.target_id) {
                refs.push(ObjectRef::new(kind.clone(), id));
            }
            refs
        } else {
            let mut refs = vec![ObjectRef::new(row.object_kind.clone(), row.object_id)];
            if let (Some(kind), Some(id)) = (&row.target_kind, row.target_id) {
                refs.push(ObjectRef::new(kind.clone(), id));
            }
            if let (Some(kind), Some(id)) = (&row.origin_kind, row.origin_id) {
                refs.push(ObjectRef::new(kind.clone(), id));
            }
            refs
        };
        row_refs[index] = refs;
    }

    let mut refs = Vec::new();
    let mut slots = Vec::new();
    for (row_index, row_refs) in row_refs.iter().enumerate() {
        for object in row_refs {
            refs.push(object.clone());
            slots.push(row_index);
        }
    }
    let mut visible = vec![true; rows.len()];
    for (index, row_refs) in row_refs.iter().enumerate() {
        if row_refs.is_empty() {
            visible[index] = false;
        }
    }
    for (objects, indexes) in refs.chunks(MAX_BATCH).zip(slots.chunks(MAX_BATCH)) {
        let grants = service
            .authz
            .check_batch(tx, principal, "view", objects)
            .await
            .map_err(Problem::from)?;
        for (offset, row_index) in indexes.iter().enumerate() {
            if !grants.get(offset).copied().unwrap_or(false) {
                visible[*row_index] = false;
            }
        }
    }
    Ok(rows
        .iter()
        .zip(visible)
        .filter(|(_, shown)| *shown)
        .map(|(row, _)| clone_row(row))
        .collect())
}

fn clone_row(row: &ActivityRow) -> ActivityRow {
    ActivityRow {
        id: row.id,
        r#type: row.r#type.clone(),
        actor_kind: row.actor_kind.clone(),
        actor_id: row.actor_id,
        object_kind: row.object_kind.clone(),
        object_id: row.object_id,
        target_kind: row.target_kind.clone(),
        target_id: row.target_id,
        origin_kind: row.origin_kind.clone(),
        origin_id: row.origin_id,
        published: row.published,
    }
}

fn module_can_read(principal: &Principal, enabled: &BTreeSet<String>, module: &str) -> bool {
    principal.scopes().has(&format!("{module}:read"))
        && (module == stube_sdk::CORE_ID || enabled.contains(module))
}

fn kind_module_can_read(principal: &Principal, enabled: &BTreeSet<String>, kind: &str) -> bool {
    kind.split_once('/')
        .is_some_and(|(module, _)| module_can_read(principal, enabled, module))
}

fn row_to_activity(row: &ActivityRow) -> Result<ActivityRecord, Problem> {
    let kind = ActivityType::from_as2_name(&row.r#type)
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let mut activity = ActivityRecord::new(
        row.id,
        kind,
        global_id(&row.actor_kind, row.actor_id)?,
        global_id(&row.object_kind, row.object_id)?,
        row.published,
    );
    if let (Some(kind), Some(id)) = (&row.target_kind, row.target_id) {
        activity = activity.target(global_id(kind, id)?);
    }
    if let (Some(kind), Some(id)) = (&row.origin_kind, row.origin_id) {
        activity = activity.origin(global_id(kind, id)?);
    }
    if row.r#type == "Delete" {
        activity = activity.tombstone();
    }
    Ok(activity)
}

fn global_id(kind: &str, id: Uuid) -> Result<GlobalId, Problem> {
    let Some((module, type_name)) = kind.split_once('/') else {
        return Err(Problem::core(CoreProblem::Internal));
    };
    GlobalId::from_parts(module, type_name, id).map_err(|error| Problem::internal(&error))
}

fn id_kind(id: &GlobalId) -> String {
    format!("{}/{}", id.module(), id.type_name())
}

async fn account_names(
    tx: &mut stube_sdk::HouseholdTx,
    household: stube_sdk::HouseholdId,
    rows: &[ActivityRow],
) -> Result<BTreeMap<Uuid, String>, Problem> {
    let account_ids: Vec<_> = rows
        .iter()
        .filter(|row| row.actor_kind == "core/account")
        .map(|row| row.actor_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if account_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let names = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT a.id, a.display_name FROM core.accounts a \
         JOIN core.memberships m ON m.account_id = a.id \
         WHERE m.household_id = $1 AND a.id = ANY($2)",
    )
    .bind(household)
    .bind(account_ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(names.into_iter().collect())
}

async fn enrich_summaries(
    service: &SearchService,
    scope: &TxScope,
    page: &mut [ActivityRecord],
) -> Result<(), Problem> {
    let mut ids = BTreeSet::new();
    for activity in page.iter() {
        if !activity.object_tombstone {
            ids.insert(activity.object.clone());
        }
        ids.extend(activity.target.iter().cloned());
        ids.extend(activity.origin.iter().cloned());
        if let Some(aggregate) = &activity.aggregate {
            ids.extend(aggregate.items.iter().cloned());
        }
    }
    let summaries = service
        .resolve_activity_summaries(scope, &ids.into_iter().collect::<Vec<_>>())
        .await?;
    let summaries: BTreeMap<_, _> = summaries
        .into_iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect();
    for activity in page {
        activity.object_summary = if activity.object_tombstone {
            None
        } else {
            summaries.get(&activity.object).cloned()
        };
        activity.target_summary = activity
            .target
            .as_ref()
            .and_then(|id| summaries.get(id).cloned());
        activity.origin_summary = activity
            .origin
            .as_ref()
            .and_then(|id| summaries.get(id).cloned());
        if let Some(aggregate) = activity.aggregate.as_mut() {
            aggregate.item_summaries = aggregate
                .items
                .iter()
                .filter_map(|id| summaries.get(id).cloned())
                .collect();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use stube_sdk::activity::{Activity as _, ActivityType, FeedQuery, NewActivity};
    use stube_sdk::{GlobalId, Jti, Principal, PrincipalKind, Scopes, time::OffsetDateTime};
    use time::Duration;
    use uuid::Uuid;

    use super::module_can_read;
    use crate::activity::tests::Fixture;

    #[test]
    fn activity_source_requires_scope_and_enablement() {
        let principal = Principal::mint(
            PrincipalKind::User,
            Jti::new("activity-scope-test"),
            ["core:read", "files:read"].into_iter().collect::<Scopes>(),
        );

        assert!(module_can_read(
            &principal,
            &BTreeSet::from(["files".to_owned()]),
            "files"
        ));
        assert!(!module_can_read(&principal, &BTreeSet::new(), "files"));
        assert!(!module_can_read(
            &principal,
            &BTreeSet::from(["photos".to_owned()]),
            "photos"
        ));
    }

    #[tokio::test]
    async fn hidden_activity_not_returned() {
        let fixture = Fixture::new().await;
        fixture.record(Fixture::sample()).await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn activity_source_without_module_scope_is_hidden() {
        let fixture = Fixture::new().await;
        let activity = Fixture::sample();
        fixture.authz.grant(activity.object.uuid(), true);
        fixture.record(activity).await;
        let principal = fixture.principal(&["core:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn activity_from_disabled_module_is_hidden() {
        let fixture = Fixture::with_enabled_modules(&[]).await;
        let activity = Fixture::sample();
        fixture.authz.grant(activity.object.uuid(), true);
        fixture.record(activity).await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn empty_capped_scan_has_cursor_to_older_visible_activity() {
        let fixture = Fixture::new().await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        fixture.authz.grant(file.uuid(), true);
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Create,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    file.clone(),
                )
                .published(OffsetDateTime::now_utc() - Duration::seconds(50_000)),
            )
            .await;
        fixture.seed_hidden_photo_activities(20_000).await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let first = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(first.items.as_slice(), &[]);
        assert!(
            first.next_cursor.is_some(),
            "a capped scan with no visible rows must still continue"
        );
        let second = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(first.next_cursor.unwrap()),
            )
            .await
            .unwrap();

        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].object, file);
    }

    #[tokio::test]
    async fn cross_module_target_without_scope_hides_activity() {
        let fixture = Fixture::new().await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(file.uuid(), true);
        fixture.authz.grant(album.uuid(), true);
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Add,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    file,
                )
                .target(album),
            )
            .await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn cross_module_origin_without_scope_hides_activity() {
        let fixture = Fixture::new().await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(file.uuid(), true);
        fixture.authz.grant(album.uuid(), true);
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Remove,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    file,
                )
                .origin(album),
            )
            .await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn delete_target_requires_visibility_but_deleted_object_does_not() {
        let fixture = Fixture::new().await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(folder.uuid(), true);
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Delete,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    file.clone(),
                )
                .origin(folder)
                .target(album.clone()),
            )
            .await;

        let with_target_scope = fixture.principal(&["core:read", "files:read", "photos:read"]);
        let hidden = fixture
            .service
            .feed(&with_target_scope, FeedQuery::new())
            .await
            .unwrap();
        assert!(
            hidden.items.is_empty(),
            "the target still needs a view grant"
        );

        fixture.authz.grant(album.uuid(), true);
        let without_target_scope = fixture.principal(&["core:read", "files:read"]);
        let hidden = fixture
            .service
            .feed(&without_target_scope, FeedQuery::new())
            .await
            .unwrap();
        assert!(
            hidden.items.is_empty(),
            "the target module still needs read scope"
        );

        let visible = fixture
            .service
            .feed(&with_target_scope, FeedQuery::new())
            .await
            .unwrap();
        assert_eq!(visible.items.len(), 1);
        assert!(visible.items[0].object_tombstone);
        assert_eq!(visible.items[0].object, file);
        assert_eq!(visible.items[0].target.as_ref(), Some(&album));
    }

    #[tokio::test]
    async fn partial_visibility_counts_visible_only() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        let start = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        for index in 0..40_i64 {
            let photo = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
            fixture.authz.grant(photo.uuid(), index < 10);
            fixture.authz.grant(album.uuid(), true);
            fixture
                .record(
                    NewActivity::new(ActivityType::Add, actor.clone(), photo)
                        .target(album.clone())
                        .published(start + Duration::seconds(index * 5)),
                )
                .await;
        }
        let principal = fixture.principal(&["core:read", "photos:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].aggregate.as_ref().unwrap().total_items, 10);
    }

    #[tokio::test]
    async fn add_to_private_album_hidden() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let photo = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(photo.uuid(), true);
        fixture
            .record(NewActivity::new(ActivityType::Add, actor, photo).target(album))
            .await;
        let principal = fixture.principal(&["core:read", "photos:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn delete_visible_through_origin_as_tombstone() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        fixture.authz.grant(folder.uuid(), true);
        fixture
            .record(NewActivity::new(ActivityType::Delete, actor, file).origin(folder))
            .await;
        let principal = fixture.principal(&["core:read", "files:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].object_tombstone);
    }

    #[tokio::test]
    async fn moved_file_history_follows_new_place() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let origin = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        let target = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        fixture.authz.grant(file.uuid(), true);
        fixture.authz.grant(origin.uuid(), true);
        fixture
            .record(
                NewActivity::new(ActivityType::Move, actor, file)
                    .origin(origin)
                    .target(target.clone()),
            )
            .await;
        let principal = fixture.principal(&["core:read", "files:read"]);
        assert_eq!(
            fixture
                .service
                .feed(&principal, FeedQuery::new())
                .await
                .unwrap()
                .items
                .as_slice(),
            &[]
        );

        fixture.authz.grant(target.uuid(), true);
        assert_eq!(
            fixture
                .service
                .feed(&principal, FeedQuery::new())
                .await
                .unwrap()
                .items
                .len(),
            1
        );

        fixture.authz.grant(target.uuid(), false);
        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.as_slice(), &[]);
    }

    #[tokio::test]
    async fn object_feed_includes_target_and_origin() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let photo = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(album.uuid(), true);
        fixture.authz.grant(photo.uuid(), true);
        fixture
            .record(NewActivity::new(ActivityType::Add, actor, photo.clone()).target(album.clone()))
            .await;
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Remove,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    photo,
                )
                .origin(album.clone()),
            )
            .await;
        let principal = fixture.principal(&["core:read", "photos:read"]);

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new().object(album))
            .await
            .unwrap();

        assert_eq!(page.items.len(), 2);
    }

    #[tokio::test]
    async fn invisible_object_is_404() {
        let fixture = Fixture::new().await;
        let principal = fixture.principal(&["core:read", "photos:read"]);
        let object = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();

        let problem = fixture
            .service
            .feed(&principal, FeedQuery::new().object(object))
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn aggregate_never_repeats_across_pages() {
        let fixture = Fixture::new().await;
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        let start = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        for minutes_ago in [30_i64, 25, 0, -5] {
            let photo = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
            fixture.authz.grant(photo.uuid(), true);
            fixture.authz.grant(album.uuid(), true);
            fixture
                .record(
                    NewActivity::new(ActivityType::Add, actor.clone(), photo)
                        .target(album.clone())
                        .published(start + Duration::minutes(minutes_ago)),
                )
                .await;
        }
        let principal = fixture.principal(&["core:read", "photos:read"]);

        let first = fixture
            .service
            .feed(&principal, FeedQuery::new().limit(1))
            .await
            .unwrap();
        let cursor = first.next_cursor.clone().unwrap();
        let second = fixture
            .service
            .feed(&principal, FeedQuery::new().limit(1).cursor(cursor))
            .await
            .unwrap();

        assert_eq!(first.items.len(), 1);
        assert_eq!(second.items.len(), 1);
        assert_ne!(first.items[0].id, second.items[0].id);
        assert_eq!(first.items[0].aggregate.as_ref().unwrap().total_items, 2);
        assert_eq!(second.items[0].aggregate.as_ref().unwrap().total_items, 2);
    }
}
