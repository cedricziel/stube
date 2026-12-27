//! A person's switches: only what they changed is stored.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stube_sdk::notify::{Channels, NotificationKind};

/// What one account changed in one household.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overrides {
    /// By category.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<String, ChannelOverrides>,
}

/// The channels of one category a person set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelOverrides {
    /// The inbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_app: Option<bool>,
}

impl Overrides {
    /// The channels `kind` reaches this person on: their choice, else the default.
    #[must_use]
    pub fn effective(&self, kind: &NotificationKind) -> Channels {
        let mut channels = kind.default_channels;
        if let Some(in_app) = self
            .categories
            .get(&kind.category)
            .and_then(|chosen| chosen.in_app)
        {
            channels = if in_app {
                Channels::in_app()
            } else {
                Channels::none()
            };
        }
        channels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(default: Channels) -> NotificationKind {
        NotificationKind::new("photos.album-photos", "photos-albums", "Albums")
            .default_channels(default)
    }

    fn chose(category: &str, in_app: bool) -> Overrides {
        serde_json::from_value(serde_json::json!({
            "categories": { category: { "in_app": in_app } }
        }))
        .unwrap()
    }

    #[test]
    fn default_channels_apply_without_override() {
        for default in [Channels::in_app(), Channels::none()] {
            assert_eq!(Overrides::default().effective(&kind(default)), default);
        }
    }

    #[test]
    fn override_wins_over_default() {
        assert_eq!(
            chose("photos-albums", false).effective(&kind(Channels::in_app())),
            Channels::none()
        );
        assert_eq!(
            chose("photos-albums", true).effective(&kind(Channels::none())),
            Channels::in_app()
        );
    }

    #[test]
    fn unknown_category_is_ignored_at_resolution() {
        assert_eq!(
            chose("gone", false).effective(&kind(Channels::in_app())),
            Channels::in_app()
        );
    }
}
