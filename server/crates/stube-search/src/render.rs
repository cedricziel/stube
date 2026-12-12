use std::collections::BTreeMap;

use stube_sdk::time::OffsetDateTime;
use stube_sdk::{GlobalId, ObjectSummary};

use crate::query::Candidate;

pub(crate) fn activity_actor_name(
    actor: &GlobalId,
    names: &BTreeMap<uuid::Uuid, String>,
) -> Option<String> {
    (actor.module() == "core" && actor.type_name() == "account")
        .then(|| names.get(&actor.uuid()).cloned())
        .flatten()
}

#[derive(Clone)]
pub(crate) struct RenderCandidate {
    pub(crate) candidate: Candidate,
    pub(crate) score: f32,
    pub(crate) snippet: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RenderedHit {
    pub(crate) id: GlobalId,
    pub(crate) summary: ObjectSummary,
    pub(crate) score: f32,
    pub(crate) snippet: String,
    pub(crate) sort_updated_at: OffsetDateTime,
}

pub(crate) fn render_page(
    candidates: &[RenderCandidate],
    summaries: &[ObjectSummary],
    limit: usize,
) -> Vec<RenderedHit> {
    let summaries: BTreeMap<GlobalId, &ObjectSummary> = summaries
        .iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect();
    candidates
        .iter()
        .filter_map(|candidate| {
            let id = GlobalId::from_parts(
                candidate.candidate.kind.split_once('/')?.0,
                candidate.candidate.kind.split_once('/')?.1,
                candidate.candidate.object_id,
            )
            .ok()?;
            let summary = summaries.get(&id)?;
            Some(RenderedHit {
                id,
                summary: (*summary).clone(),
                score: candidate.score,
                snippet: candidate.snippet.clone(),
                sort_updated_at: candidate.candidate.updated_at,
            })
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stube_sdk::ObjectSummary;
    use stube_sdk::time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn former_member_actor_has_no_name() {
        let actor = GlobalId::from_parts(
            "core",
            "account",
            Uuid::parse_str("00000000-0000-7000-8000-000000000001").unwrap(),
        )
        .unwrap();

        let name = activity_actor_name(&actor, &BTreeMap::new());

        assert_eq!(name, None);
    }

    fn candidate(id: u128) -> RenderCandidate {
        RenderCandidate {
            candidate: Candidate {
                object_id: object_uuid(id),
                kind: "files/file".to_owned(),
                updated_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
            },
            score: 1.0,
            snippet: "invoice body".to_owned(),
        }
    }

    fn summary(id: u128, title: &str) -> ObjectSummary {
        let id = GlobalId::from_parts("files", "file", object_uuid(id)).unwrap();
        ObjectSummary::new(
            id,
            "files/file",
            title,
            "file",
            OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
            "/files/file",
        )
    }

    fn object_uuid(id: u128) -> Uuid {
        Uuid::parse_str(&format!("00000000-0000-7000-8000-{id:012x}")).unwrap()
    }

    #[test]
    fn renamed_object_shows_current_title() {
        let candidate = candidate(1);
        let summaries = [summary(1, "Renamed invoice")];

        let page = render_page(&[candidate], &summaries, 1);

        assert_eq!(page[0].summary.title, "Renamed invoice");
    }

    #[test]
    fn resolver_omission_drops_item_and_refills_page() {
        let candidates = [candidate(1), candidate(2), candidate(3)];
        let summaries = [summary(2, "Second"), summary(3, "Third")];

        let page = render_page(&candidates, &summaries, 2);

        assert_eq!(
            page.iter()
                .map(|hit| hit.id.uuid().as_u128())
                .collect::<Vec<_>>(),
            [object_uuid(2).as_u128(), object_uuid(3).as_u128()]
        );
    }
}
