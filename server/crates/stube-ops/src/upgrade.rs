//! `stube upgrade`: the step before an update. It makes a database-only copy of the
//! instance when the new binary will change the schema of a database that holds data, so
//! that the way back is a restore of that copy. The server migrates afterwards.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sqlx::PgConnection;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::schedule::{complete, destination};
use super::{Error, FULL, KnownMigrations, Result, root, setting, snapshot};

/// The states of the schema whose newest `pre-upgrade` set is kept.
const KEEP: usize = 2;
/// How long to wait for a backup that holds the destination.
const WAIT: Duration = Duration::from_secs(30 * 60);
const WITHOUT_COPY: &str = "STUBE_UPGRADE__WITHOUT_COPY";

/// What the applied migrations say about the update this binary brings.
#[derive(Debug, PartialEq, Eq)]
enum Plan {
    /// Nothing is applied: a new database, nothing to protect.
    Fresh,
    /// The database holds every migration this binary has.
    Current,
    /// Migrations the server will apply, as `source (from X to Y)`.
    Pending(Vec<String>),
    /// The database holds a migration this binary lacks: `source version N`.
    Newer(String),
}

/// `applied` and `known` hold the newest migration of each source.
fn plan(applied: &BTreeMap<String, u32>, known: &KnownMigrations) -> Plan {
    if applied.is_empty() {
        return Plan::Fresh;
    }
    if let Some((source, version)) = applied
        .iter()
        .find(|(source, version)| known.get(*source).is_none_or(|latest| *version > latest))
    {
        return Plan::Newer(format!("{source} version {version}"));
    }
    let pending: Vec<String> = known
        .iter()
        .filter_map(|(source, latest)| match applied.get(source) {
            Some(version) if version >= latest => None,
            Some(version) => Some(format!("{source} (from {version} to {latest})")),
            None => Some(format!("{source} (new, to {latest})")),
        })
        .collect();
    if pending.is_empty() {
        Plan::Current
    } else {
        Plan::Pending(pending)
    }
}

/// What to do about a copy.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Copy,
    /// The update goes on and says so: nowhere to put a copy.
    WithoutCopy,
}

fn decide(destination_configured: bool) -> Action {
    if destination_configured {
        Action::Copy
    } else {
        Action::WithoutCopy
    }
}

/// What a copy that failed means for the update.
fn after_failure(error: &Error, switch: bool) -> Result<Outcome> {
    let cause = cause(error);
    if switch {
        say(&format!(
            "updating without a copy because {WITHOUT_COPY} is set: {cause}"
        ));
        return Ok(Outcome::WithoutCopy(cause));
    }
    Err(Error::Upgrade(format!(
        "the update was stopped before anything was changed, because no copy could be made: \
         {cause}. Fix that and update again, or set {WITHOUT_COPY}=true to update without a copy"
    )))
}

/// How an update that was going to change the schema went on, as the server shows it.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Copied,
    /// No destination is configured.
    NoDestination,
    /// A destination is configured, could not take the copy, and the switch let the update go on.
    WithoutCopy(String),
}

/// `update.json` next to the master key file, where the server looks. It is no setting of its
/// own: an older server refuses one it does not know, and both already know the key file.
fn record_file(master_key_file: &Path) -> PathBuf {
    master_key_file.with_file_name("update.json")
}

/// Leaves the outcome where the server reads it, replacing the record of the update before. It
/// is a courtesy: a failure to write it never stops an update.
fn leave_record(outcome: &Outcome) {
    let file = record_file(&setting(
        "STUBE_SERVER__MASTER_KEY_FILE",
        "/keys/master.key",
    ));
    if let Err(error) = write_record(&file, outcome, OffsetDateTime::now_utc()) {
        say(&format!(
            "could not leave the record of this update for the server: {error}"
        ));
    }
}

fn write_record(file: &Path, outcome: &Outcome, at: OffsetDateTime) -> io::Result<()> {
    let (name, reason) = match outcome {
        Outcome::Copied => ("copied", None),
        Outcome::NoDestination => ("no_destination", None),
        Outcome::WithoutCopy(reason) => ("without_copy", Some(reason.as_str())),
    };
    let at = at.format(&Rfc3339).map_err(io::Error::other)?;
    let record = serde_json::json!({"at": at, "outcome": name, "reason": reason});
    let staged = file.with_extension("json.tmp");
    fs::write(&staged, record.to_string())?;
    fs::rename(&staged, file)
}

fn cause(error: &Error) -> String {
    match error {
        Error::Full => FULL.to_owned(),
        Error::Destination => format!(
            "the backup destination is not reachable or has lost its .stube-backup marker \
             ({}); reconnect it",
            root().display()
        ),
        Error::Running => "another backup kept the destination busy for 30 minutes".to_owned(),
        Error::Storage(error) => format!("storage unavailable: {error}"),
        Error::Integrity(what) => format!("the copy failed its check: {what}"),
        Error::Unreadable(path) => format!("cannot read {path}: permission denied"),
        _ => "the database could not be read or dumped; check the backup login, PostgreSQL \
              and its tools"
            .to_owned(),
    }
}

fn say(line: &str) {
    let _ = writeln!(io::stderr(), "stube upgrade: {line}");
}

async fn applied(conn: &mut PgConnection) -> Result<BTreeMap<String, u32>> {
    let present: bool =
        sqlx::query_scalar("SELECT to_regclass('core.schema_migrations') IS NOT NULL")
            .fetch_one(&mut *conn)
            .await?;
    if !present {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<(String, i32)> =
        sqlx::query_as("SELECT source, max(version) FROM core.schema_migrations GROUP BY source")
            .fetch_all(conn)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(source, version)| Some((source, u32::try_from(version).ok()?)))
        .collect())
}

/// Keeps the newest set of each state of the schema, and only the newest [`KEEP`] states.
/// A set is the way back to the state it was made from: an update that stops half way
/// leaves a new state, and a retry must not cost the set made before it.
fn prune_states(dir: &Path) -> Result<()> {
    let sets = complete(dir, "pre-upgrade")?;
    let mut states: Vec<String> = Vec::new();
    let mut keep: Vec<&Path> = Vec::new();
    for (_, path) in sets.iter().rev() {
        let digest = super::verify::inventory(path)?.applied_set_digest;
        if !states.contains(&digest) && states.len() < KEEP {
            states.push(digest);
            keep.push(path);
        }
    }
    for (_, path) in &sets {
        if !keep.contains(&path.as_path()) {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

async fn copy() -> Result<PathBuf> {
    destination(&root())?;
    let deadline = Instant::now() + WAIT;
    let set = loop {
        match snapshot::create("pre-upgrade", None).await {
            Err(Error::Running) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            other => break other?,
        }
    };
    destination(&root())?;
    prune_states(&root().join("pre-upgrade"))?;
    Ok(set)
}

pub(super) async fn run(known: &KnownMigrations, plan_only: bool) -> Result<Option<PathBuf>> {
    let (_, mut conn) = snapshot::connect().await?;
    let configured = std::env::var_os("STUBE_BACKUP__DIR").is_some_and(|dir| !dir.is_empty());
    match plan(&applied(&mut conn).await?, known) {
        Plan::Fresh => say("a new database: no update to protect, no copy needed"),
        Plan::Current => say("the database is current: nothing to update, no copy needed"),
        Plan::Newer(what) => {
            return Err(Error::Upgrade(format!(
                "this server is older than the database (it holds {what}). Nothing was changed. \
                 To go back to this version, restore the copy made before the update (see \
                 docs/operations/backup.md, \"Going back to an older version\"); otherwise \
                 update the server to the newest version"
            )));
        }
        Plan::Pending(list) => {
            say(&format!("to be updated: {}", list.join(", ")));
            let action = decide(configured);
            if plan_only {
                say(match action {
                    Action::Copy => "a copy of the database would be made first",
                    Action::WithoutCopy => "no copy would be made: no backup destination is set",
                });
                return Ok(None);
            }
            match action {
                Action::WithoutCopy => {
                    say(
                        "the update runs without a copy: no backup destination is configured \
                         (set STUBE_BACKUP_PATH, see docs/operations/backup.md)",
                    );
                    leave_record(&Outcome::NoDestination);
                }
                Action::Copy => {
                    let switch = std::env::var(WITHOUT_COPY).is_ok_and(|v| v == "true");
                    match copy().await {
                        Ok(set) => {
                            say(&format!("copy made and checked: {}", set.display()));
                            leave_record(&Outcome::Copied);
                            return Ok(Some(set));
                        }
                        Err(error) => leave_record(&after_failure(&error, switch)?),
                    }
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn versions(rows: &[(&str, u32)]) -> BTreeMap<String, u32> {
        rows.iter().map(|(s, v)| ((*s).to_owned(), *v)).collect()
    }

    #[test]
    fn a_fresh_database_needs_no_copy() {
        let known = versions(&[("core/db", 3)]);
        assert_eq!(plan(&BTreeMap::new(), &known), Plan::Fresh);
    }

    #[test]
    fn a_pending_migration_needs_a_copy() {
        let known = versions(&[("core/db", 3), ("m_files", 2)]);
        assert_eq!(
            plan(&versions(&[("core/db", 3), ("m_files", 2)]), &known),
            Plan::Current
        );
        assert_eq!(
            plan(&versions(&[("core/db", 3), ("m_files", 1)]), &known),
            Plan::Pending(vec!["m_files (from 1 to 2)".to_owned()])
        );
        // A module that was switched on since the last start.
        assert_eq!(
            plan(&versions(&[("core/db", 3)]), &known),
            Plan::Pending(vec!["m_files (new, to 2)".to_owned()])
        );
    }

    #[test]
    fn a_database_newer_than_the_binary_is_refused() {
        let known = versions(&[("core/db", 3)]);
        assert_eq!(
            plan(&versions(&[("core/db", 4)]), &known),
            Plan::Newer("core/db version 4".to_owned())
        );
        assert_eq!(
            plan(&versions(&[("core/db", 3), ("m_notes", 1)]), &known),
            Plan::Newer("m_notes version 1".to_owned())
        );
    }

    #[test]
    fn no_destination_is_a_line_not_a_stop() {
        assert_eq!(decide(false), Action::WithoutCopy);
        assert_eq!(decide(true), Action::Copy);
    }

    #[test]
    fn a_destination_that_cannot_take_the_copy_stops_unless_switched() {
        for error in [
            Error::Full,
            Error::Destination,
            Error::Running,
            Error::Database,
        ] {
            let Err(Error::Upgrade(message)) = after_failure(&error, false) else {
                panic!("{error:?} must stop the update");
            };
            assert!(message.contains("before anything was changed"), "{message}");
            assert!(message.contains(WITHOUT_COPY), "{message}");
            assert!(matches!(
                after_failure(&error, true),
                Ok(Outcome::WithoutCopy(_))
            ));
        }
        let Err(Error::Upgrade(message)) = after_failure(&Error::Full, false) else {
            panic!("a full destination must stop the update");
        };
        assert!(message.contains("destination is full"), "{message}");
    }

    fn pre_upgrade_set(dir: &Path, name: &str, created: &str, state: char) -> io::Result<()> {
        let set = dir.join(name);
        fs::create_dir_all(&set)?;
        let manifest = serde_json::json!({"format":1,"kind":"pre-upgrade","status":"complete",
            "stube_version":"0.1.0","postgres_major":16,"applied_set_digest":state.to_string().repeat(64),
            "created_at":created,
            "database":{"file":"database.dump","bytes":1,"sha256":"a".repeat(64)},
            "key":{"versions":[{"version":1,"fingerprint":"v1:1234567890abcdef"}]},
            "blobs":{"mode":"none","count":0,"bytes":0,"objects":[],"metadata":{}},
            "rows":{"core.blobs":0}});
        fs::write(set.join("manifest.json"), manifest.to_string())?;
        fs::write(set.join("database.dump"), b"x")
    }

    fn kept(dir: &Path, names: &[&str]) -> Vec<String> {
        names
            .iter()
            .filter(|name| dir.join(name).exists())
            .map(|name| (*name).to_owned())
            .collect()
    }

    #[test]
    fn an_update_that_stops_half_way_keeps_the_copy_made_before_it() -> Result<()> {
        let dir = crate::temp()?;
        let sets = dir.path().join("pre-upgrade");
        // Migration 13 applies and 14 fails: the next copy is of a new state, and so is the
        // retry an hour later. The first set is the only one the older server can run on.
        pre_upgrade_set(&sets, "original", "2026-01-01T00:00:00Z", 'a')?;
        pre_upgrade_set(&sets, "partial", "2026-01-01T00:10:00Z", 'b')?;
        prune_states(&sets)?;
        assert_eq!(
            kept(&sets, &["original", "partial"]),
            ["original", "partial"]
        );
        pre_upgrade_set(&sets, "partial-again", "2026-01-01T02:00:00Z", 'b')?;
        prune_states(&sets)?;
        assert_eq!(
            kept(&sets, &["original", "partial", "partial-again"]),
            ["original", "partial-again"]
        );
        Ok(())
    }

    #[test]
    fn only_the_newest_two_states_are_kept_and_other_kinds_are_left_alone() -> Result<()> {
        let dir = crate::temp()?;
        let sets = dir.path().join("pre-upgrade");
        for (name, created, state) in [
            ("a", "2026-01-01T00:00:00Z", 'a'),
            ("b", "2026-01-02T00:00:00Z", 'b'),
            ("c", "2026-01-03T00:00:00Z", 'c'),
        ] {
            pre_upgrade_set(&sets, name, created, state)?;
        }
        let manual = dir.path().join("manual");
        pre_upgrade_set(&manual, "m", "2026-01-01T00:00:00Z", 'a')?;
        prune_states(&sets)?;
        assert_eq!(kept(&sets, &["a", "b", "c"]), ["b", "c"]);
        assert!(manual.join("m").exists());
        Ok(())
    }

    #[test]
    fn a_pre_upgrade_set_holds_no_files() -> Result<()> {
        let dir = crate::temp()?;
        pre_upgrade_set(dir.path(), "a", "2026-01-01T00:00:00Z", 'a')?;
        let manifest = super::super::verify::inventory(&dir.path().join("a"))?;
        assert!(!manifest.blobs.included());
        assert_eq!(manifest.kind, "pre-upgrade");
        Ok(())
    }

    #[test]
    fn a_set_that_is_not_a_pre_upgrade_set_cannot_claim_to_hold_no_files() -> Result<()> {
        let dir = crate::temp()?;
        pre_upgrade_set(dir.path(), "a", "2026-01-01T00:00:00Z", 'a')?;
        let path = dir.path().join("a/manifest.json");
        let text = fs::read_to_string(&path)?.replace("\"pre-upgrade\"", "\"manual\"");
        fs::write(&path, text)?;
        assert!(super::super::verify::inventory(&dir.path().join("a")).is_err());
        Ok(())
    }

    #[test]
    fn the_record_lies_next_to_the_master_key() {
        assert_eq!(
            record_file(Path::new("/keys/master.key")),
            Path::new("/keys/update.json")
        );
    }

    #[test]
    fn what_became_of_an_update_is_left_for_the_server() -> io::Result<()> {
        let dir = crate::temp()?;
        let file = dir.path().join("update.json");
        let at = time::macros::datetime!(2026-12-26 10:30:00 UTC);
        write_record(&file, &Outcome::Copied, at)?;
        let record: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(
            record,
            serde_json::json!({"at": "2026-12-26T10:30:00Z", "outcome": "copied", "reason": null})
        );
        // The newest update replaces the one before it.
        write_record(
            &file,
            &Outcome::WithoutCopy("the backup destination is full".into()),
            at,
        )?;
        let record: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(record["outcome"], "without_copy");
        assert_eq!(record["reason"], "the backup destination is full");
        write_record(&file, &Outcome::NoDestination, at)?;
        let record: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(record["outcome"], "no_destination");
        assert_eq!(
            fs::read_dir(dir.path())?.count(),
            1,
            "no temporary file is left"
        );
        Ok(())
    }
}
