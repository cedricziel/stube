use stube_sdk::activity::{ActivityAggregate, ActivityRecord, ActivityType};
use stube_sdk::time::OffsetDateTime;
use uuid::Uuid;

/// Combines adjacent activities after visibility filtering.
pub(crate) fn aggregate(records: Vec<ActivityRecord>) -> Vec<ActivityRecord> {
    let mut groups = Vec::new();
    let mut current: Option<Vec<ActivityRecord>> = None;
    for record in records {
        match current.as_mut() {
            Some(group) if can_append(group, &record) => group.push(record),
            Some(_) => {
                if let Some(finished) = finish(current.take().unwrap_or_default()) {
                    groups.push(finished);
                }
                current = Some(vec![record]);
            }
            None => current = Some(vec![record]),
        }
    }
    if let Some(group) = current
        && let Some(finished) = finish(group)
    {
        groups.push(finished);
    }
    groups
}

pub(crate) fn keyset(item: &ActivityRecord) -> (OffsetDateTime, Uuid) {
    item.aggregate
        .as_ref()
        .map_or((item.published, item.id), |aggregate| {
            (aggregate.last_published, aggregate.last_activity_id)
        })
}

fn can_append(group: &[ActivityRecord], next: &ActivityRecord) -> bool {
    let Some(newest) = group.first() else {
        return false;
    };
    let Some(oldest) = group.last() else {
        return false;
    };
    let time_since_previous = oldest.published - next.published;
    let span = newest.published - next.published;
    group.len() < 1_000
        && matches!(
            newest.kind,
            ActivityType::Create
                | ActivityType::Add
                | ActivityType::Update
                | ActivityType::Remove
                | ActivityType::Delete
        )
        && newest.kind == next.kind
        && newest.actor == next.actor
        && newest.object.module() == next.object.module()
        && newest.object.type_name() == next.object.type_name()
        && newest.target == next.target
        && newest.origin == next.origin
        && time_since_previous <= time::Duration::minutes(10)
        && span <= time::Duration::minutes(60)
}

fn finish(group: Vec<ActivityRecord>) -> Option<ActivityRecord> {
    let newest = group.first()?;
    if group.len() == 1 {
        return group.into_iter().next();
    }
    let Some(oldest) = group.last() else {
        return group.into_iter().next();
    };
    let total_items = u32::try_from(group.len()).unwrap_or(1_000);
    let material = format!("{}:{}:{total_items}", newest.id, oldest.id);
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"stube-activity-group");
    let aggregate_id = Uuid::new_v5(&namespace, material.as_bytes());
    let aggregate = ActivityAggregate::new(
        total_items,
        oldest.published,
        group
            .iter()
            .take(10)
            .map(|item| item.object.clone())
            .collect(),
    )
    .keyset(oldest.id, oldest.published);
    let mut result = group.into_iter().next()?;
    result.id = aggregate_id;
    result.aggregate = Some(aggregate);
    Some(result)
}

#[cfg(test)]
mod tests {
    use stube_sdk::activity::{ActivityRecord, ActivityType};
    use stube_sdk::{GlobalId, time::OffsetDateTime};
    use uuid::Uuid;

    use super::aggregate;

    fn id(kind: &str, value: u128) -> GlobalId {
        let (module, type_name) = kind.split_once('/').unwrap();
        GlobalId::from_parts(
            module,
            type_name,
            Uuid::parse_str(&format!("00000000-0000-7000-8000-{value:012x}")).unwrap(),
        )
        .unwrap()
    }

    fn adds(count: u32, every_seconds: i64) -> Vec<ActivityRecord> {
        let actor = id("core/account", 1);
        let album = id("photos/album", 2);
        (0..count)
            .rev()
            .map(|index| {
                ActivityRecord::new(
                    Uuid::from_u128(u128::from(index) + 100),
                    ActivityType::Add,
                    actor.clone(),
                    id("photos/photo", u128::from(index) + 10),
                    OffsetDateTime::from_unix_timestamp(
                        1_700_000_000 + i64::from(index) * every_seconds,
                    )
                    .unwrap(),
                )
                .target(album.clone())
            })
            .collect()
    }

    #[test]
    fn forty_adds_become_one_collection_with_own_id() {
        let members = adds(40, 5);
        let member_ids: Vec<_> = members.iter().map(|member| member.id).collect();

        let grouped = aggregate(members);

        assert_eq!(grouped.len(), 1);
        let group = &grouped[0];
        let aggregate = group.aggregate.as_ref().unwrap();
        assert_eq!(aggregate.total_items, 40);
        assert!(!member_ids.contains(&group.id));
        assert_eq!(aggregate.items.len(), 10);
    }

    #[test]
    fn fifteen_minute_gap_splits_burst() {
        let grouped = aggregate(adds(2, 15 * 60));

        assert_eq!(grouped.len(), 2);
        assert!(grouped.iter().all(|item| item.aggregate.is_none()));
    }
}
