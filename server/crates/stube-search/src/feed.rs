use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use stube_db::Db;
use stube_db::households::member_names;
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

/// The keyset of the last scanned row plus the activities of a withheld open group.
///
/// `carry` is the base64url of the 16-byte IDs of the visible members, newest first.
/// Cursors sealed before it existed decode with an empty carry.
#[derive(Debug, Serialize, Deserialize)]
struct FeedCursor {
    published: String,
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carry: Option<String>,
}

/// Where a request resumes: after a scanned row, with the members of a withheld group.
#[derive(Debug, Default)]
struct Resume {
    after: Option<(OffsetDateTime, Uuid)>,
    carry: Vec<Uuid>,
}

/// Most members a withheld group can have: a group of 1,000 is full and never withheld.
const MAX_CARRY: usize = crate::aggregate::MAX_GROUP - 1;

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
    let resume = open_cursor(cursors, principal, fingerprint, query.cursor.as_deref())?;
    let scope = TxScope::from_principal(principal)?;
    // Asked first: a miss of its cache takes a connection of its own.
    let enabled = service.household_modules.enabled_set(household).await?;
    let mut tx = service.tx_source.begin(&scope).await?;
    if let Some(object) = &query.object
        && (!module_can_read(principal, &enabled, object.module())
            || !object_is_visible(service, &mut tx, principal, object).await?)
    {
        return Err(Problem::core(CoreProblem::NotFound));
    }

    // Carried members count against the authorization budget, so a request never
    // authorizes more than `PAGE_SCAN_LIMIT` rows and still advances past the frontier.
    let scan_limit = PAGE_SCAN_LIMIT - i64::try_from(resume.carry.len()).unwrap_or_default();
    let mut candidates = load_carried(&mut tx, household, &resume.carry).await?;
    let rows = load_rows(
        &mut tx,
        household,
        resume.after,
        query.object.as_ref(),
        scan_limit + 1,
    )
    .await?;
    let has_older_candidates = i64::try_from(rows.len()).unwrap_or(i64::MAX) > scan_limit;
    let scanned_rows = &rows[..rows
        .len()
        .min(usize::try_from(scan_limit).unwrap_or(usize::MAX))];
    candidates.extend_from_slice(scanned_rows);
    let visible = filter_visible(service, &mut tx, principal, &enabled, &candidates).await?;
    tx.commit().await?;
    let actor_names = account_names(&service.db, household, &visible).await?;

    let mut activities = visible
        .iter()
        .map(row_to_activity)
        .collect::<Result<Vec<_>, _>>()?;
    for activity in &mut activities {
        activity.actor_name = crate::render::activity_actor_name(&activity.actor, &actor_names);
    }
    let mut grouped = crate::aggregate::aggregate(activities);
    let limit = query.limit.unwrap_or(20).clamp(1, 100) as usize;
    let visible_groups_remain = grouped.len() > limit;
    let withheld = if visible_groups_remain {
        None
    } else {
        rows.get(scanned_rows.len()).and_then(|oldest_candidate| {
            withhold_open_tail(&mut grouped, &visible, oldest_candidate)
        })
    };
    let has_more = visible_groups_remain || has_older_candidates;
    let mut page: Vec<_> = grouped.into_iter().take(limit).collect();
    enrich_summaries(service, &scope, &mut page).await?;
    let next_cursor = if has_more {
        let frontier = scanned_rows.last().map(|row| (row.published, row.id));
        if let Some(carry) = withheld {
            frontier.map(|keyset| (keyset, carry))
        } else if visible_groups_remain {
            page.last()
                .map(|group| (crate::aggregate::keyset(group), Vec::new()))
        } else {
            frontier.map(|keyset| (keyset, Vec::new()))
        }
        .map(|(keyset, carry)| seal_cursor(cursors, principal, fingerprint, keyset, &carry))
        .transpose()?
    } else {
        None
    };
    Ok(FeedPage::new(page, next_cursor))
}

/// Withholds the last group when older candidates could still join it.
///
/// A burst is shown whole or not yet. When the trailing group is open the page leaves
/// it out and returns its members' IDs for the cursor to carry. The next request loads
/// them again, reauthorizes them with the older rows after the scanned frontier and
/// groups them anew. The scan frontier always moves forward, so a burst that starts a
/// scan, or spans several, is still held back whole and each request stays bounded.
fn withhold_open_tail(
    grouped: &mut Vec<ActivityRecord>,
    visible: &[ActivityRow],
    oldest_candidate: &ActivityRow,
) -> Option<Vec<Uuid>> {
    let tail = grouped.last()?;
    if !crate::aggregate::may_continue(tail, oldest_candidate.published) {
        return None;
    }
    let members = tail
        .aggregate
        .as_ref()
        .map_or(1, |aggregate| aggregate.total_items as usize);
    let first = visible.len().checked_sub(members)?;
    let carry: Vec<Uuid> = visible[first..].iter().map(|row| row.id).collect();
    (carry.len() <= MAX_CARRY).then(|| {
        grouped.pop();
        carry
    })
}

fn open_cursor(
    cursors: &dyn Cursors,
    principal: &Principal,
    fingerprint: [u8; 32],
    token: Option<&str>,
) -> Result<Resume, Problem> {
    let Some(token) = token else {
        return Ok(Resume::default());
    };
    let value = cursors
        .open(principal, "activity", fingerprint, token)
        .map_err(|_| invalid_cursor())?;
    let cursor: FeedCursor = serde_json::from_value(value).map_err(|_| invalid_cursor())?;
    let published =
        OffsetDateTime::parse(&cursor.published, &Rfc3339).map_err(|_| invalid_cursor())?;
    let id = Uuid::parse_str(&cursor.id).map_err(|_| invalid_cursor())?;
    Ok(Resume {
        after: Some((published, id)),
        carry: decode_carry(cursor.carry.as_deref())?,
    })
}

fn seal_cursor(
    cursors: &dyn Cursors,
    principal: &Principal,
    fingerprint: [u8; 32],
    (published, id): (OffsetDateTime, Uuid),
    carry: &[Uuid],
) -> Result<String, Problem> {
    let published = published
        .format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))?;
    let value = serde_json::to_value(FeedCursor {
        published,
        id: id.to_string(),
        carry: encode_carry(carry),
    })
    .map_err(|error| Problem::internal(&error))?;
    cursors.seal(principal, "activity", fingerprint, &value)
}

/// Packs IDs as raw bytes so a full carry of 999 stays near 21 KiB before sealing.
fn encode_carry(ids: &[Uuid]) -> Option<String> {
    (!ids.is_empty()).then(|| {
        let bytes: Vec<u8> = ids.iter().flat_map(|id| *id.as_bytes()).collect();
        URL_SAFE_NO_PAD.encode(bytes)
    })
}

fn decode_carry(token: Option<&str>) -> Result<Vec<Uuid>, Problem> {
    let Some(token) = token else {
        return Ok(Vec::new());
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| invalid_cursor())?;
    if !bytes.len().is_multiple_of(16) || bytes.len() / 16 > MAX_CARRY {
        return Err(invalid_cursor());
    }
    Ok(bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|chunk| Uuid::from_bytes(*chunk))
        .collect())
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

/// Loads the carried members of a withheld group again, newest first.
///
/// An activity purged since is skipped; the rest are authorized with the scanned rows.
async fn load_carried(
    tx: &mut stube_sdk::HouseholdTx,
    household: stube_sdk::HouseholdId,
    ids: &[Uuid],
) -> Result<Vec<ActivityRow>, Problem> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as::<_, ActivityRow>(
        "SELECT id, type, actor_kind, actor_id, object_kind, object_id, target_kind, \
                target_id, origin_kind, origin_id, published \
         FROM core.activities \
         WHERE household_id = $1 AND id = ANY($2) \
         ORDER BY published DESC, id DESC",
    )
    .bind(household)
    .bind(ids)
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
            // The deleted object has no tuples left, so its origin carries the grant;
            // a Delete without one is invisible whatever else it names.
            match (&row.origin_kind, row.origin_id) {
                (Some(kind), Some(id)) => {
                    let mut refs = vec![ObjectRef::new(kind.clone(), id)];
                    if let (Some(kind), Some(id)) = (&row.target_kind, row.target_id) {
                        refs.push(ObjectRef::new(kind.clone(), id));
                    }
                    refs
                }
                _ => Vec::new(),
            }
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

/// The names of those actors who are members of `household` now.
async fn account_names(
    db: &Db,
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
    member_names(db, household, &account_ids)
        .await
        .map_err(|error| Problem::internal(&error))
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
        if let Some(aggregate) = &activity.aggregate
            && !activity.object_tombstone
        {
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
        if let Some(aggregate) = activity.aggregate.as_mut()
            && !activity.object_tombstone
        {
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
    use crate::testing::EnabledModules;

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
    async fn the_feed_takes_one_connection_at_a_time() {
        let mut fixture = Fixture::new().await;
        let db = fixture.db().clone();
        let modules = EnabledModules::with_ids(&["files"]);
        modules.read_from(db.clone());
        fixture.service.household_modules = std::sync::Arc::new(modules);
        let principal = fixture.principal(&["core:read", "files:read"]);
        // One of the pool's five connections is left.
        let mut busy = Vec::new();
        for _ in 0..4 {
            busy.push(db.instance_tx().await.unwrap());
        }

        fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();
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

    /// Two visible `Add`s of one burst, split by a dense run of hidden rows so that the
    /// first scan ends between them. `leading_hidden` puts a hidden row before the first
    /// `Add`, which lets a cursor resume just before the burst.
    struct Boundary {
        fixture: Fixture,
        principal: Principal,
        first: GlobalId,
        second: GlobalId,
    }

    async fn boundary(leading_hidden: bool, older_gap: Duration) -> Boundary {
        let fixture = Fixture::new().await;
        let newest = OffsetDateTime::now_utc() - Duration::hours(1);
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        let first = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
        let second = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();
        for id in [&album, &first, &second] {
            fixture.authz.grant(id.uuid(), true);
        }
        if leading_hidden {
            fixture
                .record(
                    NewActivity::new(
                        ActivityType::Create,
                        actor.clone(),
                        GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap(),
                    )
                    .published(newest + Duration::seconds(1)),
                )
                .await;
        }
        fixture
            .record(
                NewActivity::new(ActivityType::Add, actor.clone(), first.clone())
                    .target(album.clone())
                    .published(newest),
            )
            .await;
        fixture
            .seed_dense_hidden_photo_activities(
                newest,
                if leading_hidden { 19_998 } else { 19_999 },
            )
            .await;
        fixture
            .record(
                NewActivity::new(ActivityType::Add, actor, second.clone())
                    .target(album)
                    .published(newest - older_gap),
            )
            .await;
        let principal = fixture.principal(&["core:read", "photos:read"]);
        Boundary {
            fixture,
            principal,
            first,
            second,
        }
    }

    #[tokio::test]
    async fn burst_across_scan_boundary_is_one_aggregate() {
        let Boundary {
            fixture, principal, ..
        } = boundary(true, Duration::seconds(30)).await;

        let first = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(
            first.items.as_slice(),
            &[],
            "an open trailing burst waits for its older members"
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
        assert_eq!(second.items[0].aggregate.as_ref().unwrap().total_items, 2);
        assert!(second.next_cursor.is_none());
    }

    #[tokio::test]
    async fn withheld_burst_is_reauthorized_when_the_cursor_continues() {
        let Boundary {
            fixture,
            principal,
            first,
            second,
        } = boundary(true, Duration::seconds(30)).await;
        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();
        assert_eq!(
            page.items.as_slice(),
            &[],
            "the burst is withheld, not shown"
        );
        fixture.authz.grant(first.uuid(), false);

        let page = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(page.next_cursor.unwrap()),
            )
            .await
            .unwrap();

        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].aggregate.is_none());
        assert_eq!(page.items[0].object, second);
    }

    #[tokio::test]
    async fn timeline_gap_closes_trailing_group_despite_older_candidates() {
        let Boundary {
            fixture,
            principal,
            first,
            second,
        } = boundary(true, Duration::minutes(20)).await;

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].object, first);
        let next = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(page.next_cursor.unwrap()),
            )
            .await
            .unwrap();
        assert_eq!(next.items.len(), 1);
        assert_eq!(next.items[0].object, second);
    }

    #[tokio::test]
    async fn open_group_that_starts_the_scan_is_withheld_until_whole() {
        let Boundary {
            fixture, principal, ..
        } = boundary(false, Duration::seconds(30)).await;

        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();

        assert_eq!(
            page.items.as_slice(),
            &[],
            "a burst that starts the scan waits for its older members"
        );
        let next = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(page.next_cursor.unwrap()),
            )
            .await
            .unwrap();
        assert_eq!(next.items.len(), 1);
        assert_eq!(next.items[0].aggregate.as_ref().unwrap().total_items, 2);
        assert!(next.next_cursor.is_none());
    }

    #[tokio::test]
    async fn revocation_strips_members_withheld_from_a_group_that_starts_the_scan() {
        let Boundary {
            fixture,
            principal,
            first,
            second,
        } = boundary(false, Duration::seconds(30)).await;
        let page = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();
        assert_eq!(page.items.as_slice(), &[]);
        fixture.authz.grant(first.uuid(), false);

        let next = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(page.next_cursor.unwrap()),
            )
            .await
            .unwrap();

        assert_eq!(next.items.len(), 1);
        assert!(next.items[0].aggregate.is_none());
        assert_eq!(next.items[0].object, second);
    }

    /// A burst whose first member starts the scan and whose last member lies beyond a
    /// second full window: `A`, 19,999 hidden rows, `B`, 19,998 hidden rows, `C`.
    async fn three_window_burst() -> (Fixture, Principal, [GlobalId; 3]) {
        let fixture = Fixture::new().await;
        let newest = OffsetDateTime::now_utc() - Duration::hours(1);
        let actor = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(album.uuid(), true);
        let photos: Vec<_> = (0..3)
            .map(|_| GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap())
            .collect();
        for (photo, published) in photos.iter().zip([
            newest,
            newest - Duration::microseconds(19_999_500),
            newest - Duration::seconds(40),
        ]) {
            fixture.authz.grant(photo.uuid(), true);
            fixture
                .record(
                    NewActivity::new(ActivityType::Add, actor.clone(), photo.clone())
                        .target(album.clone())
                        .published(published),
                )
                .await;
        }
        fixture
            .seed_dense_hidden_photo_activities(newest, 39_997)
            .await;
        let principal = fixture.principal(&["core:read", "photos:read"]);
        let [a, b, c]: [GlobalId; 3] = photos.try_into().unwrap();
        (fixture, principal, [a, b, c])
    }

    #[tokio::test]
    async fn burst_spanning_several_windows_is_emitted_once_and_whole() {
        let (fixture, principal, _) = three_window_burst().await;
        let mut cursor = None;
        let mut shown = Vec::new();
        let mut pages = 0;
        loop {
            let mut query = FeedQuery::new();
            if let Some(cursor) = cursor.take() {
                query = query.cursor(cursor);
            }
            let page = fixture.service.feed(&principal, query).await.unwrap();
            pages += 1;
            shown.extend(page.items);
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }

        assert_eq!(pages, 3, "one request per window");
        assert_eq!(shown.len(), 1, "no page shows part of the burst");
        assert_eq!(shown[0].aggregate.as_ref().unwrap().total_items, 3);
    }

    #[tokio::test]
    async fn revocation_strips_members_carried_across_several_windows() {
        let (fixture, principal, [a, b, c]) = three_window_burst().await;
        let first = fixture
            .service
            .feed(&principal, FeedQuery::new())
            .await
            .unwrap();
        assert_eq!(first.items.as_slice(), &[]);
        let second = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(first.next_cursor.unwrap()),
            )
            .await
            .unwrap();
        assert_eq!(second.items.as_slice(), &[]);
        fixture.authz.grant(a.uuid(), false);
        fixture.authz.grant(b.uuid(), false);

        let last = fixture
            .service
            .feed(
                &principal,
                FeedQuery::new().cursor(second.next_cursor.unwrap()),
            )
            .await
            .unwrap();

        assert_eq!(last.items.len(), 1);
        assert!(last.items[0].aggregate.is_none());
        assert_eq!(last.items[0].object, c);
        assert!(last.next_cursor.is_none());
    }

    #[test]
    fn carry_round_trips_at_its_maximum_and_refuses_more() {
        let ids: Vec<_> = (0..super::MAX_CARRY).map(|_| Uuid::now_v7()).collect();

        let token = super::encode_carry(&ids).unwrap();

        assert_eq!(super::decode_carry(Some(&token)).unwrap(), ids);
        assert!(super::encode_carry(&[]).is_none());
        assert_eq!(super::decode_carry(None).unwrap(), Vec::<Uuid>::new());
        let too_many: Vec<_> = (0..=super::MAX_CARRY).map(|_| Uuid::now_v7()).collect();
        assert!(super::decode_carry(super::encode_carry(&too_many).as_deref()).is_err());
        assert!(super::decode_carry(Some("AAAA")).is_err());
    }

    #[tokio::test]
    async fn delete_without_origin_is_invisible_even_with_a_visible_target() {
        let fixture = Fixture::new().await;
        let album = GlobalId::from_parts("photos", "album", Uuid::now_v7()).unwrap();
        fixture.authz.grant(album.uuid(), true);
        fixture
            .record(
                NewActivity::new(
                    ActivityType::Delete,
                    GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap(),
                    GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap(),
                )
                .target(album),
            )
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
