//! Music's schema migrations (music design D4): one schema `m_music`, every table
//! protected by row-level security through `core.enable_tenant_isolation`.

use stube_sdk::Migration;

/// The migrations of schema `m_music`.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "music",
        sql: include_str!("../migrations/0001_music.sql"),
    },
    Migration {
        version: 2,
        name: "index-tag-metadata",
        sql: include_str!("../migrations/0002_index_tag_metadata.sql"),
    },
    Migration {
        version: 3,
        name: "artwork-status",
        sql: include_str!("../migrations/0003_artwork_status.sql"),
    },
    Migration {
        version: 4,
        name: "indexed-at",
        sql: include_str!("../migrations/0004_indexed_at.sql"),
    },
    Migration {
        version: 5,
        name: "link-uploads",
        sql: include_str!("../migrations/0005_link_uploads.sql"),
    },
    Migration {
        version: 6,
        name: "file-catch-up",
        sql: include_str!("../migrations/0006_file_catch_up.sql"),
    },
    Migration {
        version: 7,
        name: "mounted-songs",
        sql: include_str!("../migrations/0007_mounted_songs.sql"),
    },
    Migration {
        version: 8,
        name: "album-covers",
        sql: include_str!("../migrations/0008_album_covers.sql"),
    },
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// `sql` without its `--` comments, so an example in a comment is not taken for a
    /// statement.
    fn without_comments(sql: &str) -> String {
        sql.lines()
            .map(|line| line.split("--").next().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The table names `sql` creates, in order of appearance.
    fn created_tables(sql: &str) -> Vec<&str> {
        sql.match_indices("CREATE TABLE ")
            .map(|(at, marker)| {
                let rest = &sql[at + marker.len()..];
                let end = rest
                    .find([' ', '('])
                    .expect("a table name follows CREATE TABLE");
                &rest[..end]
            })
            .collect()
    }

    /// The table names the migration hands to `core.enable_tenant_isolation`.
    fn isolated_tables(sql: &str) -> BTreeSet<String> {
        let start = sql
            .find("core.enable_tenant_isolation")
            .expect("the migration protects its tables");
        let array = &sql[start..];
        let open = array.find("ARRAY[").expect("the helper takes an array") + "ARRAY[".len();
        let close = array[open..].find(']').expect("the array closes") + open;
        array[open..close]
            .split('\'')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn every_table_has_tenant_isolation() {
        let sql = without_comments(MIGRATIONS[0].sql);
        let tables: BTreeSet<String> = created_tables(&sql)
            .into_iter()
            .map(str::to_owned)
            .collect();

        assert_eq!(tables.len(), 12, "{tables:?}");
        assert_eq!(isolated_tables(&sql), tables);
        for later in &MIGRATIONS[1..] {
            let sql = without_comments(later.sql);
            for table in created_tables(&sql) {
                let isolated = format!("core.enable_tenant_isolation('{table}')");
                assert!(sql.contains(&isolated), "{table}");
            }
        }
    }
}
