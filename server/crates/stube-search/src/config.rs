//! The `[search]` configuration section (search-and-activity design, "Configuration").

use serde::Deserialize;

/// `[search]`. Unknown keys fail startup through the server's section registry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct SearchConfig {
    /// Above this many visible objects a query filters after fetching candidates.
    pub prefilter_limit: u32,
    /// How many unfiltered candidates a post-filter query fetches per list.
    pub scan_window: u32,
    /// How many of the nearest candidates a post-filter query examines by meaning, to find
    /// the caller's own behind those they may not view.
    pub semantic_scan_max: u32,
    /// How many authorization checks a browse query may spend.
    pub check_budget: u32,
    /// How many unshown candidates one ranked query examines while looking for items its
    /// resolver returns.
    pub ranked_render_budget: u32,
    /// The shortest time a post-filter response takes, in milliseconds.
    pub post_filter_floor_ms: u32,
    /// The same for a post-filter search by meaning, which looks at more candidates.
    pub semantic_floor_ms: u32,
    /// Above this many vectors in a space, semantic search uses HNSW instead of a scan.
    pub exact_scan_max: u64,
    /// How long a removal blocks later submissions for the object.
    pub tombstone_days: u32,
    /// How long activities are kept.
    pub activity_retention_days: u32,
}

impl SearchConfig {
    /// The section path.
    pub const SECTION: &'static str = "search";
    /// The secret keys, relative to the section.
    pub const SECRET_KEYS: &'static [&'static str] = &[];

    /// Checks the ranges the design fixes.
    ///
    /// # Errors
    ///
    /// [`SearchConfigError`] naming the first key outside its range.
    pub fn validate(&self) -> Result<(), SearchConfigError> {
        if self.prefilter_limit > 100_000 {
            return Err(invalid(
                "search.prefilter_limit",
                "STUBE_SEARCH__PREFILTER_LIMIT",
                "must be at most 100000",
            ));
        }
        if !(100..=2_000).contains(&self.scan_window) {
            return Err(invalid(
                "search.scan_window",
                "STUBE_SEARCH__SCAN_WINDOW",
                "must be 100 to 2000",
            ));
        }
        if !(2_000..=20_000).contains(&self.semantic_scan_max) {
            return Err(invalid(
                "search.semantic_scan_max",
                "STUBE_SEARCH__SEMANTIC_SCAN_MAX",
                "must be 2000 to 20000",
            ));
        }
        if !(100..=10_000).contains(&self.check_budget) {
            return Err(invalid(
                "search.check_budget",
                "STUBE_SEARCH__CHECK_BUDGET",
                "must be 100 to 10000",
            ));
        }
        if !(200..=1_800).contains(&self.ranked_render_budget) {
            return Err(invalid(
                "search.ranked_render_budget",
                "STUBE_SEARCH__RANKED_RENDER_BUDGET",
                "must be 200 to 1800",
            ));
        }
        if self.post_filter_floor_ms > 2_000 {
            return Err(invalid(
                "search.post_filter_floor_ms",
                "STUBE_SEARCH__POST_FILTER_FLOOR_MS",
                "must be at most 2000",
            ));
        }
        if self.semantic_floor_ms > 5_000 {
            return Err(invalid(
                "search.semantic_floor_ms",
                "STUBE_SEARCH__SEMANTIC_FLOOR_MS",
                "must be at most 5000",
            ));
        }
        if self.tombstone_days == 0 {
            return Err(invalid(
                "search.tombstone_days",
                "STUBE_SEARCH__TOMBSTONE_DAYS",
                "must be at least 1",
            ));
        }
        if self.activity_retention_days < 30 {
            return Err(invalid(
                "search.activity_retention_days",
                "STUBE_SEARCH__ACTIVITY_RETENTION_DAYS",
                "must be at least 30 days",
            ));
        }
        Ok(())
    }
}

fn invalid(key: &'static str, var: &'static str, reason: &str) -> SearchConfigError {
    SearchConfigError {
        key,
        var,
        reason: reason.to_owned(),
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            prefilter_limit: 20_000,
            scan_window: 500,
            semantic_scan_max: 3_000,
            check_budget: 2_000,
            ranked_render_budget: 600,
            post_filter_floor_ms: 250,
            semantic_floor_ms: 1_000,
            exact_scan_max: 50_000,
            tombstone_days: 7,
            activity_retention_days: 365,
        }
    }
}

/// A `[search]` key outside its allowed range.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid `{key}`: {reason}; set it in the configuration file or with {var}")]
pub struct SearchConfigError {
    /// The dotted key.
    pub key: &'static str,
    /// The environment variable that sets it.
    pub var: &'static str,
    /// What is wrong.
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: serde_json::Value) -> SearchConfig {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn defaults_match_design() {
        let config = parse(serde_json::json!({}));

        assert_eq!(config, SearchConfig::default());
        assert_eq!(config.prefilter_limit, 20_000);
        assert_eq!(config.scan_window, 500);
        assert_eq!(config.semantic_scan_max, 3_000);
        assert_eq!(config.check_budget, 2_000);
        assert_eq!(config.ranked_render_budget, 600);
        assert_eq!(config.post_filter_floor_ms, 250);
        assert_eq!(config.semantic_floor_ms, 1_000);
        assert_eq!(config.exact_scan_max, 50_000);
        assert_eq!(config.tombstone_days, 7);
        assert_eq!(config.activity_retention_days, 365);
        config.validate().unwrap();
    }

    #[test]
    fn retention_below_30_days_is_rejected() {
        let config = parse(serde_json::json!({ "activity_retention_days": 29 }));

        let error = config.validate().unwrap_err();
        assert_eq!(error.key, "search.activity_retention_days");
        assert!(error.to_string().contains("search.activity_retention_days"));
    }

    #[test]
    fn ranked_render_budget_outside_200_to_1800_is_rejected() {
        for value in [199, 1_801] {
            let config = parse(serde_json::json!({ "ranked_render_budget": value }));

            let error = config.validate().unwrap_err();
            assert_eq!(error.key, "search.ranked_render_budget", "{value}");
            assert_eq!(error.var, "STUBE_SEARCH__RANKED_RENDER_BUDGET", "{value}");
        }
        for value in [200, 1_800] {
            parse(serde_json::json!({ "ranked_render_budget": value }))
                .validate()
                .unwrap();
        }
    }

    #[test]
    fn keys_outside_their_range_are_rejected() {
        for (key, value) in [
            ("prefilter_limit", 100_001),
            ("scan_window", 99),
            ("scan_window", 2_001),
            ("semantic_scan_max", 1_999),
            ("semantic_scan_max", 20_001),
            ("check_budget", 10_001),
            ("post_filter_floor_ms", 2_001),
            ("semantic_floor_ms", 5_001),
            ("tombstone_days", 0),
        ] {
            let config = parse(serde_json::json!({ key: value }));

            let error = config.validate().unwrap_err();
            assert_eq!(error.key, format!("search.{key}"), "{key} = {value}");
        }
    }
}
