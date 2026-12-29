//! The folders of the server's disks that Stube offers to households: those of the
//! settings file, and those a server admin added inside a top folder (manage-mounts D6).
//! Everything that attaches, scans, watches or opens a mounted folder asks here.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_sdk::{HouseholdId, ModuleCtx, Problem};

use crate::config::{FilesConfig, MountConfig};

/// The member of the instance settings that holds the added folders, by id.
pub(crate) const ADDED: &str = "added";

/// The most folders a server admin can add.
pub(crate) const MAX_ADDED: usize = 50;
/// The longest label, in characters.
pub(crate) const MAX_LABEL: usize = 80;
/// The longest path below a top folder, in bytes.
pub(crate) const MAX_PATH: usize = 1024;

/// A folder a server admin added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Added {
    /// The top folder's id in the settings file.
    pub(crate) root: String,
    /// The folder below it.
    pub(crate) path: String,
    /// What people read.
    pub(crate) label: String,
    /// The newest restore of the database when a server admin last vouched for the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) restore: Option<String>,
}

/// Why an added folder is not offered, although nobody removed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Withheld {
    /// The settings file no longer names its top folder.
    TopFolderGone,
    /// The database was restored since, maybe on another computer. A server admin has to
    /// confirm that the folder is still the right one.
    Restored,
}

/// What the settings file and the server admins offer, as of one moment.
#[derive(Debug, Clone, Default)]
pub(crate) struct Offered {
    mounts: BTreeMap<String, MountConfig>,
    /// The households a server admin allows, on top of the settings file.
    admin: BTreeMap<String, Vec<String>>,
}

impl Offered {
    pub(crate) async fn read(ctx: &ModuleCtx) -> Result<Self, Problem> {
        let settings = ctx.instance_settings()?;
        let document = settings.get().await?;
        let restore = if added(&document).is_empty() {
            None
        } else {
            settings.last_restore().await?
        };
        let config: FilesConfig = ctx.config().map_err(|error| Problem::internal(&error))?;
        Ok(Self::of(&config, &document, restore.as_deref()))
    }

    /// What `document` and `config` offer after the restore `restore`.
    fn of(config: &FilesConfig, document: &Value, restore: Option<&str>) -> Self {
        let mut mounts = config.external_mounts.clone();
        for (id, folder) in added(document) {
            if withheld(config, &folder, restore).is_none()
                && let Some(spec) = spec(config, &folder)
            {
                mounts.entry(id).or_insert(spec);
            }
        }
        Self {
            mounts,
            admin: admin_lists(document),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &MountConfig)> {
        self.mounts.iter()
    }

    /// The folder `id`, whoever may use it.
    pub(crate) fn get(&self, id: &str) -> Option<&MountConfig> {
        self.mounts.get(id)
    }

    /// The folder `id` while `household` may use it.
    pub(crate) fn allowed(&self, household: HouseholdId, id: &str) -> Option<&MountConfig> {
        self.get(id)
            .filter(|_| crate::mounts::allows(household, &self.households(id)))
    }

    /// The households that may use the folder `id`; `["*"]` for all of them.
    pub(crate) fn households(&self, id: &str) -> Vec<String> {
        self.get(id).map_or_else(Vec::new, |spec| {
            effective_households(&spec.households, self.admin.get(id))
        })
    }
}

/// The added folders in the instance settings `document`. One that cannot be read is
/// left out: it is then offered to nobody.
pub(crate) fn added(document: &Value) -> BTreeMap<String, Added> {
    let folders = document.get(ADDED).and_then(Value::as_object);
    folders
        .into_iter()
        .flatten()
        .filter_map(|(id, folder)| Some((id.clone(), Added::deserialize(folder).ok()?)))
        .collect()
}

/// Why `folder` is not offered after the restore `restore`; `None` while it is.
pub(crate) fn withheld(
    config: &FilesConfig,
    folder: &Added,
    restore: Option<&str>,
) -> Option<Withheld> {
    if !config.mount_roots.contains_key(&folder.root) {
        return Some(Withheld::TopFolderGone);
    }
    (folder.restore.as_deref() != restore).then_some(Withheld::Restored)
}

/// How the added `folder` is mounted; `None` without its top folder.
pub(crate) fn spec(config: &FilesConfig, folder: &Added) -> Option<MountConfig> {
    let top = config.mount_roots.get(&folder.root)?.path.clone();
    Some(MountConfig {
        path: top.join(&folder.path),
        read_only: true,
        households: Vec::new(),
        scan_interval: SCAN_INTERVAL,
        watch: true,
        one_filesystem: true,
        inside: Some(top),
        label: Some(folder.label.clone()),
    })
}

/// How often an added folder is scanned fully: the default of the settings file.
const SCAN_INTERVAL: Duration = crate::config::default_scan_interval();

/// The households `configured` and the server admin's list `admin` allow together, with
/// `["*"]` in either admitting every household (files design D25).
pub(crate) fn effective_households(
    configured: &[String],
    admin: Option<&Vec<String>>,
) -> Vec<String> {
    let mut effective: Vec<String> = configured
        .iter()
        .chain(admin.into_iter().flatten())
        .cloned()
        .collect();
    if effective.iter().any(|entry| entry == "*") {
        return vec!["*".to_owned()];
    }
    effective.sort();
    effective.dedup();
    effective
}

/// The households a server admin allows per folder, as the instance settings hold them.
pub(crate) fn admin_lists(document: &Value) -> BTreeMap<String, Vec<String>> {
    let lists = document.get("mounts").and_then(Value::as_object);
    lists
        .into_iter()
        .flatten()
        .map(|(id, list)| {
            let households = list.as_array().into_iter().flatten();
            let households = households.filter_map(Value::as_str).map(str::to_owned);
            (id.clone(), households.collect())
        })
        .collect()
}

/// The folder `path` below the top folder `top`, spelled the one way it is stored.
///
/// # Errors
///
/// What a person has to change.
pub(crate) fn relative(path: &str) -> Result<&str, &'static str> {
    if path.is_empty() {
        return Err("must be a folder inside the top folder, not the top folder itself");
    }
    if path.len() > MAX_PATH {
        return Err("is too long");
    }
    if path.starts_with('/') {
        return Err("must start at the top folder, without a `/` in front");
    }
    if path.contains('\0') || path.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err("must not contain `.`, `..` or an empty part");
    }
    if path.split('/').any(|part| part.starts_with('.')) {
        return Err("must not contain a hidden folder");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    fn config() -> FilesConfig {
        FilesConfig::parse(&json!({
            "external_mounts": {"media": {"path": "/srv/media", "read_only": true, "households": ["*"]}},
            "mount_roots": {"disk": {"path": "/srv/disk"}},
        }))
        .unwrap()
    }

    fn document() -> Value {
        json!({
            "added": {
                "a1": {"root": "disk", "path": "films/old", "label": "Films"},
                "gone": {"root": "other", "path": "films", "label": "Films"},
                "media": {"root": "disk", "path": "films", "label": "Shadow"},
                "odd": {"root": 3},
            },
            "mounts": {"a1": ["*"]},
        })
    }

    #[test]
    fn an_added_folder_is_mounted_inside_its_top_folder() {
        let offered = Offered::of(&config(), &document(), None);

        let films = offered.get("a1").unwrap();
        assert_eq!(films.path, PathBuf::from("/srv/disk/films/old"));
        assert_eq!(films.inside, Some(PathBuf::from("/srv/disk")));
        assert!(films.read_only && films.one_filesystem);
        assert_eq!(films.label.as_deref(), Some("Films"));
        assert_eq!(offered.households("a1"), ["*"]);
    }

    #[test]
    fn a_folder_without_its_top_folder_is_not_offered() {
        let offered = Offered::of(&config(), &document(), None);
        assert!(offered.get("gone").is_none());
        assert!(offered.get("odd").is_none());
        assert_eq!(offered.households("gone"), [""; 0]);
    }

    #[test]
    fn the_settings_file_wins_over_an_added_folder_with_its_id() {
        let offered = Offered::of(&config(), &document(), None);
        assert_eq!(
            offered.get("media").unwrap().path,
            PathBuf::from("/srv/media")
        );
    }

    #[test]
    fn after_a_restore_an_added_folder_waits_and_a_configured_one_does_not() {
        let offered = Offered::of(&config(), &document(), Some("r1"));
        assert!(offered.get("a1").is_none());
        assert!(offered.get("media").is_some());

        let mut confirmed = document();
        confirmed["added"]["a1"]["restore"] = json!("r1");
        assert!(
            Offered::of(&config(), &confirmed, Some("r1"))
                .get("a1")
                .is_some()
        );
        assert!(
            Offered::of(&config(), &confirmed, Some("r2"))
                .get("a1")
                .is_none()
        );
    }

    #[test]
    fn only_a_plain_path_below_the_top_folder_is_taken() {
        assert_eq!(relative("films/old ones"), Ok("films/old ones"));
        for path in [
            "",
            "/",
            "/etc",
            "..",
            "films/..",
            "films/../../etc",
            ".",
            "./films",
            "films//old",
            "films/",
            ".ssh",
            "films/.hidden",
            "a\0b",
        ] {
            assert!(relative(path).is_err(), "{path:?}");
        }
        assert!(relative(&"a".repeat(MAX_PATH)).is_ok());
        assert!(relative(&"a".repeat(MAX_PATH + 1)).is_err());
    }
}
