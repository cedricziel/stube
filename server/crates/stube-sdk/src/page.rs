//! Cursor pagination (R30): `PageRequest` in, `Page<T>` out, with cursors sealed to the
//! caller, operation and query by the [`Cursors`] service.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::principal::Principal;
use crate::problem::Problem;

/// The page size when the client sends none.
pub const DEFAULT_LIMIT: u32 = 50;

/// The largest page size; larger requests are clamped.
pub const MAX_LIMIT: u32 = 200;

/// The `cursor` and `limit` query parameters of a list operation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
    /// The `next_cursor` of the previous page; absent for the first page.
    pub cursor: Option<String>,
    /// The requested page size. Accepted as a number or a numeric string, so a query
    /// struct that flattens `PageRequest` (where `serde_urlencoded` hands over strings)
    /// still parses it.
    #[serde(default, deserialize_with = "number_or_string")]
    pub limit: Option<u32>,
}

fn number_or_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(u32),
        Text(String),
    }
    match Option::<Raw>::deserialize(d)? {
        None => Ok(None),
        Some(Raw::Number(n)) => Ok(Some(n)),
        Some(Raw::Text(text)) => text
            .parse()
            .map(Some)
            .map_err(|_| serde::de::Error::custom("limit must be a non-negative integer")),
    }
}

impl PageRequest {
    /// The page size to use: [`DEFAULT_LIMIT`] when absent, clamped to
    /// `1..=`[`MAX_LIMIT`] (so `limit=0` returns one item).
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
    }
}

/// One page of a list response: `{"items": [...], "next_cursor": "..." | null}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The items of this page.
    pub items: Vec<T>,
    /// The cursor of the next page; `null` on the last page.
    pub next_cursor: Option<String>,
}

/// The query fingerprint a cursor is bound to: SHA-256 of `query` as JSON, with object
/// keys sorted and any top-level `cursor` and `limit` dropped. Pass the operation's
/// filter parameters, with its `PageRequest` flattened in (`#[serde(flatten)]`) or left
/// out, so a cursor issued for one filter does not open for another. Use ordered
/// collections (`Vec`, `BTreeSet`) in it: a `HashSet` serializes in a different order
/// per request, and its cursors would not open.
///
/// # Errors
///
/// `internal` (the cause is logged) when `query` does not serialize to JSON.
pub fn query_fingerprint(query: &impl Serialize) -> Result<[u8; 32], Problem> {
    let mut params = serde_json::to_value(query).map_err(|e| Problem::internal(&e))?;
    if let Some(params) = params.as_object_mut() {
        params.remove("cursor");
        params.remove("limit");
    }
    // `serde_json::Map` keeps its keys sorted, so equal queries give equal bytes.
    Ok(Sha256::digest(params.to_string()).into())
}

/// Seals and opens pagination cursors (design §10). A cursor is encrypted and bound to
/// the caller (account or link), household, operation and query fingerprint, and holds
/// the keyset of the last item already returned.
pub trait Cursors: Send + Sync {
    /// Seals `keyset` for `principal`, operation `op` and the SHA-256 `query_fp` of the
    /// canonical query parameters other than `cursor` and `limit`.
    ///
    /// # Errors
    ///
    /// `internal` when sealing fails.
    fn seal(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, Problem>;

    /// Opens a cursor sealed for the same principal, operation and query.
    ///
    /// # Errors
    ///
    /// `400 validation` (pointing at `cursor`) for any other cursor.
    fn open(
        &self,
        principal: &Principal,
        op: &str,
        query_fp: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, Problem>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn query_fingerprint_ignores_paging_and_field_order() {
        #[derive(Serialize)]
        struct Query<'a> {
            folder: &'a str,
            sort: &'a str,
            #[serde(flatten)]
            page: PageRequest,
        }
        #[derive(Serialize)]
        struct Reordered<'a> {
            sort: &'a str,
            folder: &'a str,
        }
        let query = |cursor: Option<&str>, limit, folder| Query {
            folder,
            sort: "name",
            page: PageRequest {
                cursor: cursor.map(str::to_owned),
                limit,
            },
        };

        let first = query_fingerprint(&query(None, None, "a")).unwrap();
        assert_eq!(
            first,
            query_fingerprint(&query(Some("c"), Some(10), "a")).unwrap()
        );
        assert_eq!(
            first,
            query_fingerprint(&Reordered {
                sort: "name",
                folder: "a"
            })
            .unwrap()
        );
        assert_ne!(first, query_fingerprint(&query(None, None, "b")).unwrap());
    }

    #[test]
    fn limit_defaults_to_50_and_clamps_to_200() {
        let page = |limit| PageRequest {
            cursor: None,
            limit,
        };
        assert_eq!(page(None).limit(), 50);
        assert_eq!(page(Some(10)).limit(), 10);
        assert_eq!(page(Some(200)).limit(), 200);
        assert_eq!(page(Some(201)).limit(), 200);
        assert_eq!(page(Some(0)).limit(), 1);
        let parsed: PageRequest = serde_json::from_value(json!({"cursor": "c"})).unwrap();
        assert_eq!((parsed.cursor.as_deref(), parsed.limit()), (Some("c"), 50));
    }

    #[test]
    fn flattened_limit_parses_from_a_string() {
        #[derive(Deserialize)]
        struct ListQuery {
            #[expect(dead_code, reason = "present to model a filter next to the page")]
            q: Option<String>,
            #[serde(flatten)]
            page: PageRequest,
        }
        let query: ListQuery = serde_json::from_value(json!({"q": "x", "limit": "10"})).unwrap();
        assert_eq!(query.page.limit(), 10);
        let query: ListQuery = serde_json::from_value(json!({"q": "x"})).unwrap();
        assert_eq!(query.page.limit(), 50);
        assert!(serde_json::from_value::<ListQuery>(json!({"limit": "ten"})).is_err());
    }

    #[test]
    fn page_serializes_next_cursor_null() {
        let last = Page {
            items: vec![1, 2],
            next_cursor: None,
        };
        assert_eq!(
            serde_json::to_value(&last).unwrap(),
            json!({"items": [1, 2], "next_cursor": null})
        );
        let more = Page {
            items: Vec::<u8>::new(),
            next_cursor: Some("abc".to_owned()),
        };
        assert_eq!(serde_json::to_value(&more).unwrap()["next_cursor"], "abc");
    }
}
