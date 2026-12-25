//! A set whose database a newer server migrated cannot be served by this one, so it is
//! refused before anything changes. The dump's own migration records say which it is,
//! for sets of every age.

use std::path::Path;

use super::{Error, KnownMigrations, Result, pg};

/// Refuses `set` when its database records a migration this server does not have.
pub(super) async fn check(set: &Path, made_by: &str, known: &KnownMigrations) -> Result<()> {
    let records = pg::migration_records(&set.join("database.dump")).await?;
    match unknown(&records, known)? {
        None => Ok(()),
        Some(migration) => Err(Error::Newer {
            made_by: made_by.to_owned(),
            migration,
        }),
    }
}

/// What to tell the person whose set `current` refuses. Builds of one version number, as
/// every `edge` image is, are not told apart by it.
pub(super) fn message(made_by: &str, current: &str, migration: &str) -> String {
    if made_by == current {
        format!(
            "this backup was made by a newer build of Stube than this server (its database \
             holds {migration}). Update the server to the newest version, then restore; \
             nothing was changed"
        )
    } else {
        format!(
            "this backup was made by Stube {made_by}, which is newer than this server \
             ({current}): its database holds {migration}. Update the server to {made_by} or \
             later, then restore; nothing was changed"
        )
    }
}

fn records_damaged() -> Error {
    Error::Integrity("the migration records in database.dump".to_owned())
}

/// The first record in the `COPY` data of `core.schema_migrations` that `known` lacks.
fn unknown(records: &str, known: &KnownMigrations) -> Result<Option<String>> {
    let mut lines = records.lines();
    lines
        .find(|line| line.starts_with("COPY core.schema_migrations (source, version,"))
        .ok_or_else(records_damaged)?;
    for line in lines.take_while(|line| *line != "\\.") {
        let mut fields = line.split('\t');
        let source = fields.next().ok_or_else(records_damaged)?;
        let version: u32 = fields
            .next()
            .and_then(|version| version.parse().ok())
            .ok_or_else(records_damaged)?;
        if known.get(source).is_none_or(|latest| version > *latest) {
            return Ok(Some(format!("{source} version {version}")));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(rows: &str) -> String {
        format!(
            "SET row_security = off;\n\
             COPY core.schema_migrations (source, version, name, checksum) FROM stdin;\n\
             {rows}\\.\n"
        )
    }

    #[test]
    fn versions_are_named_only_when_they_tell_the_builds_apart() {
        let same = message("0.1.0", "0.1.0", "core/db version 9");
        assert_eq!(
            same,
            "this backup was made by a newer build of Stube than this server (its database \
             holds core/db version 9). Update the server to the newest version, then restore; \
             nothing was changed"
        );
        let other = message("0.3.0", "0.2.0", "core/db version 9");
        assert_eq!(
            other,
            "this backup was made by Stube 0.3.0, which is newer than this server (0.2.0): its \
             database holds core/db version 9. Update the server to 0.3.0 or later, then \
             restore; nothing was changed"
        );
    }

    #[test]
    fn only_a_migration_this_server_lacks_is_newer() {
        let known = KnownMigrations::from([("core/db".to_owned(), 2), ("m_files".to_owned(), 1)]);
        let first = |rows| unknown(&records(rows), &known).ok().flatten();
        // An older set, and one of this server's own.
        assert_eq!(first("core/db\t1\ta\tx\ncore/db\t2\tb\tx\n"), None);
        assert_eq!(first("m_files\t1\ta\tx\n"), None);
        assert_eq!(
            first("core/db\t3\tc\tx\n").as_deref(),
            Some("core/db version 3")
        );
        // A module this server does not have.
        assert_eq!(
            first("m_notes\t1\ta\tx\n").as_deref(),
            Some("m_notes version 1")
        );
        assert!(unknown("SET row_security = off;\n", &known).is_err());
    }
}
