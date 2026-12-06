//! Cursor pagination (R30): `PageRequest` in, `Page<T>` out, with cursors sealed to the
//! caller, operation and query by the [`Cursors`] service.

use serde::{Deserialize, Serialize};

use crate::principal::Principal;
use crate::problem::Problem;

/// The page size when the client sends none.
pub const DEFAULT_LIMIT: u32 = 50;

/// The largest page size; larger requests are clamped.
pub const MAX_LIMIT: u32 = 200;

/// The `cursor` and `limit` query parameters of a list operation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PageRequest {
    /// The `next_cursor` of the previous page; absent for the first page.
    #[serde(default)]
    pub cursor: Option<String>,
    /// The requested page size.
    #[serde(default)]
    pub limit: Option<u32>,
}

impl PageRequest {
    /// The page size to use: [`DEFAULT_LIMIT`] when absent, clamped to
    /// `1..=`[`MAX_LIMIT`].
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
    }
}

/// One page of a list response: `{"items": [...], "next_cursor": "..." | null}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page<T> {
    /// The items of this page.
    pub items: Vec<T>,
    /// The cursor of the next page; `null` on the last page.
    pub next_cursor: Option<String>,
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
