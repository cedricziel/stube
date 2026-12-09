use serde::{Deserialize, Serialize};
use stube_sdk::page::{Cursors, query_fingerprint};
use stube_sdk::search::SearchQuery;
use stube_sdk::{GlobalId, Principal, Problem};
use time::format_description::well_known::Rfc3339;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum SearchCursor {
    Ranked { shown: Vec<u64> },
    Browse { updated_at: String, id: String },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankedItem<T> {
    pub(crate) id: GlobalId,
    pub(crate) value: T,
}

pub(crate) fn ranked_page<T: Clone>(
    candidates: &[RankedItem<T>],
    shown: &[u64],
    limit: usize,
) -> (Vec<RankedItem<T>>, Vec<u64>, bool) {
    let page: Vec<_> = candidates
        .iter()
        .filter(|item| !shown.contains(&id_hash(&item.id)))
        .take(limit)
        .cloned()
        .collect();
    let mut next_shown = shown.to_vec();
    for hash in page.iter().map(|item| id_hash(&item.id)) {
        if !next_shown.contains(&hash) {
            next_shown.push(hash);
        }
    }
    let more = candidates
        .iter()
        .any(|item| !next_shown.contains(&id_hash(&item.id)));
    (page, next_shown, more)
}

pub(crate) fn id_hash(id: &GlobalId) -> u64 {
    id.to_string()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

pub(crate) fn should_seal(shown: &[u64], more: bool) -> bool {
    more && !shown.is_empty()
}

pub(crate) fn next_cursor(
    cursors: &dyn Cursors,
    principal: &Principal,
    query: &SearchQuery,
    ranked: bool,
    shown: &[u64],
    page: &[crate::render::RenderedHit],
    has_more: bool,
) -> Result<Option<String>, Problem> {
    if !has_more || page.is_empty() || (ranked && !should_seal(shown, true)) {
        return Ok(None);
    }
    let cursor = if ranked {
        SearchCursor::Ranked {
            shown: shown.to_vec(),
        }
    } else {
        let last = page
            .last()
            .ok_or_else(|| Problem::core(stube_sdk::CoreProblem::Internal))?;
        SearchCursor::Browse {
            updated_at: last
                .sort_updated_at
                .format(&Rfc3339)
                .map_err(|error| Problem::internal(&error))?,
            id: last.id.uuid().to_string(),
        }
    };
    seal(cursors, principal, query, &cursor).map(Some)
}

pub(crate) fn open(
    cursors: &dyn Cursors,
    principal: &Principal,
    query: &SearchQuery,
) -> Result<Option<SearchCursor>, Problem> {
    let Some(token) = query.cursor.as_deref() else {
        return Ok(None);
    };
    let fingerprint = query_fingerprint(&query_value(query))?;
    let value = cursors
        .open(principal, "search", fingerprint, token)
        .map_err(|_| invalid_cursor())?;
    serde_json::from_value(value)
        .map(Some)
        .map_err(|_| invalid_cursor())
}

pub(crate) fn seal(
    cursors: &dyn Cursors,
    principal: &Principal,
    query: &SearchQuery,
    cursor: &SearchCursor,
) -> Result<String, Problem> {
    let fingerprint = query_fingerprint(&query_value(query))?;
    let value = serde_json::to_value(cursor).map_err(|error| Problem::internal(&error))?;
    cursors.seal(principal, "search", fingerprint, &value)
}

pub(crate) fn invalid_cursor() -> Problem {
    Problem::module(
        "search",
        "invalid-cursor",
        http::StatusCode::BAD_REQUEST,
        "Invalid search cursor",
    )
}

fn query_value(query: &SearchQuery) -> serde_json::Value {
    let mut types = query.types.clone();
    types.sort();
    types.dedup();
    let mut facets = query.facets.clone();
    facets.sort();
    facets.dedup();
    let mut facet_filters = std::collections::BTreeMap::<String, Vec<String>>::new();
    for filter in &query.facet_filters {
        let values = facet_filters.entry(filter.key.clone()).or_default();
        values.extend(filter.values.iter().cloned());
    }
    for values in facet_filters.values_mut() {
        values.sort();
        values.dedup();
    }
    let facet_filters: Vec<_> = facet_filters
        .into_iter()
        .map(|(key, values)| serde_json::json!({"key": key, "values": values}))
        .collect();
    serde_json::json!({
        "text": query.text.trim(),
        "types": types,
        "facet_filters": facet_filters,
        "facets": facets,
        "mode": query.mode,
        "space": query.space,
        "updated_after": query.updated_after.map(|date| date.unix_timestamp_nanos().to_string()),
        "updated_before": query.updated_before.map(|date| date.unix_timestamp_nanos().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::Value;
    use stube_sdk::page::Cursors;
    use stube_sdk::search::SearchQuery;
    use stube_sdk::{FieldError, HouseholdId, Jti, PrincipalKind, Scopes};

    use super::*;

    fn id(value: u128) -> GlobalId {
        GlobalId::from_parts(
            "files",
            "file",
            uuid::Uuid::parse_str(&format!("00000000-0000-7000-8000-{value:012x}")).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn no_repeats_while_documents_are_indexed() {
        let first = id(1);
        let candidates = [
            RankedItem {
                id: id(3),
                value: "new",
            },
            RankedItem {
                id: first.clone(),
                value: "shown",
            },
            RankedItem {
                id: id(2),
                value: "next",
            },
            RankedItem {
                id: id(4),
                value: "later",
            },
        ];

        let (page, shown, more) = ranked_page(&candidates, &[id_hash(&first)], 2);

        assert_eq!(
            page.iter().map(|item| item.value).collect::<Vec<_>>(),
            ["new", "next"]
        );
        assert!(more);
        assert_eq!(shown, [id_hash(&first), id_hash(&id(3)), id_hash(&id(2))]);
    }

    struct BoundCursors {
        state: Mutex<Option<(Principal, [u8; 32], Value)>>,
    }

    impl Cursors for BoundCursors {
        fn seal(
            &self,
            principal: &Principal,
            _op: &str,
            query_fp: [u8; 32],
            keyset: &Value,
        ) -> Result<String, Problem> {
            *self.state.lock().unwrap() = Some((principal.clone(), query_fp, keyset.clone()));
            Ok("cursor".to_owned())
        }

        fn open(
            &self,
            principal: &Principal,
            _op: &str,
            query_fp: [u8; 32],
            _cursor: &str,
        ) -> Result<Value, Problem> {
            let Some((owner, fingerprint, keyset)) = self.state.lock().unwrap().clone() else {
                return Err(Problem::validation([FieldError::new("/cursor", "invalid")]));
            };
            if owner != *principal || fingerprint != query_fp {
                return Err(Problem::validation([FieldError::new("/cursor", "invalid")]));
            }
            Ok(keyset)
        }
    }

    fn principal(account: u128) -> Principal {
        let account_id =
            uuid::Uuid::parse_str(&format!("00000000-0000-7000-8000-{account:012x}")).unwrap();
        let household_id = uuid::Uuid::parse_str("00000000-0000-7000-8000-000000000009").unwrap();
        Principal::mint(
            PrincipalKind::User,
            Jti::new(format!("search-{account}")),
            Scopes::default(),
        )
        .with_account_id(stube_sdk::AccountId::from_uuid(account_id).unwrap())
        .with_household_id(HouseholdId::from_uuid(household_id).unwrap())
    }

    fn cursor_service() -> BoundCursors {
        BoundCursors {
            state: Mutex::new(None),
        }
    }

    fn issue(cursors: &dyn Cursors, principal: &Principal, query: &SearchQuery) {
        cursors
            .seal(
                principal,
                "search",
                query_fingerprint(&query_value(query)).unwrap(),
                &serde_json::to_value(SearchCursor::Ranked { shown: vec![1] }).unwrap(),
            )
            .unwrap();
    }

    #[test]
    fn cursor_of_other_user_is_invalid_cursor_problem() {
        let cursors = cursor_service();
        let alice = principal(1);
        let bob = principal(2);
        let mut query = SearchQuery::new("invoice");
        issue(&cursors, &alice, &query);
        query.cursor = Some("cursor".to_owned());

        let problem = open(&cursors, &bob, &query).unwrap_err();

        assert_eq!(
            problem.type_uri(),
            "urn:stube:problem:search:invalid-cursor"
        );
    }

    #[test]
    fn cursor_for_other_query_is_invalid_cursor_problem() {
        let cursors = cursor_service();
        let alice = principal(1);
        let original = SearchQuery::new("invoice");
        issue(&cursors, &alice, &original);
        let mut changed = SearchQuery::new("receipt");
        changed.cursor = Some("cursor".to_owned());

        let problem = open(&cursors, &alice, &changed).unwrap_err();

        assert_eq!(
            problem.type_uri(),
            "urn:stube:problem:search:invalid-cursor"
        );
    }

    #[test]
    fn hidden_only_matches_yield_null_cursor() {
        let cursors = cursor_service();
        let principal = principal(1);
        let query = SearchQuery::new("private");

        let next = next_cursor(&cursors, &principal, &query, true, &[], &[], true).unwrap();

        assert_eq!(next, None);
    }
}
