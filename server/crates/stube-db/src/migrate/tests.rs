use super::*;

const fn m(version: u32) -> Migration {
    Migration {
        version,
        name: "m",
        sql: "",
    }
}

#[test]
fn gap_in_versions_is_rejected() {
    static GAP: [Migration; 2] = [m(1), m(3)];
    static FROM_ZERO: [Migration; 1] = [m(0)];
    static OK: [Migration; 2] = [m(1), m(2)];
    let err = MigrationSource::module("files", &GAP)
        .validate()
        .unwrap_err();
    assert!(
        matches!(
            err,
            MigrateError::VersionGap {
                expected: 2,
                found: 3,
                ..
            }
        ),
        "{err}"
    );
    assert!(
        MigrationSource::module("files", &FROM_ZERO)
            .validate()
            .is_err()
    );
    MigrationSource::module("photo-tags", &OK)
        .validate()
        .unwrap();
}

/// Runs the schema-only check for a migration of `m_files`.
fn check(sql: &str) -> Result<(), String> {
    schema_only::check("m_files", sql)
}

fn rejected(sql: &str, reason: &str) {
    let err = check(sql).expect_err(sql);
    assert!(err.contains(reason), "{sql}: {err}");
}

#[test]
fn top_level_update_is_rejected() {
    rejected("UPDATE items SET size_bytes = 0;", "UPDATE");
    rejected(
        "CREATE TABLE a (x int);\n  insert into items values (1)",
        "INSERT",
    );
    rejected("COPY items FROM '/etc/passwd'", "COPY");
    rejected(
        "MERGE INTO items USING other ON true WHEN MATCHED THEN DELETE",
        "MERGE",
    );
    rejected("TRUNCATE items", "TRUNCATE");
}

#[test]
fn dml_in_dollar_quoted_body_is_allowed() {
    check(
        "CREATE OR REPLACE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $body$
         BEGIN
           UPDATE items SET size_bytes = 0 WHERE id = NEW.id;
           DELETE FROM tags WHERE item_id = NEW.id;
           RETURN NEW;
         END $body$;",
    )
    .unwrap();
}

#[test]
fn dml_keyword_in_string_or_comment_is_allowed() {
    check(
        "-- UPDATE items later\n\
         /* DELETE /* nested */ everything */\n\
         CREATE TABLE items (note text DEFAULT 'INSERT; DELETE', \"update\" int);\n\
         COMMENT ON TABLE items IS E'it''s \\' DELETE';",
    )
    .unwrap();
}

#[test]
fn top_level_do_block_is_rejected() {
    rejected("DO $$ BEGIN UPDATE items SET size_bytes = 0; END $$", "DO");
}

#[test]
fn data_modifying_cte_is_rejected() {
    rejected(
        "WITH removed AS (DELETE FROM core.schema_migrations RETURNING source) \
         SELECT count(*) FROM removed",
        "DELETE",
    );
}

#[test]
fn dollar_quote_outside_function_is_rejected() {
    rejected("COMMENT ON TABLE items IS $$hidden$$", "dollar-quoted");
}

#[test]
fn foreign_schema_reference_is_rejected() {
    rejected("CREATE VIEW v AS SELECT * FROM m_photos.albums", "m_photos");
    rejected("CREATE VIEW v AS SELECT * FROM core.memberships", "core");
    rejected("CREATE VIEW v AS SELECT * FROM \"public\".t", "public");
    check("CREATE VIEW v AS SELECT i.id FROM m_files.items i").unwrap();
}

#[test]
fn core_helper_call_is_allowed() {
    check(
        "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL);
         SELECT core.enable_tenant_isolation('items');
         CREATE VIEW mine AS SELECT * FROM items WHERE household_id = core.current_household();",
    )
    .unwrap();
}

#[test]
fn policy_and_rls_statements_are_rejected() {
    rejected("CREATE POLICY share_read ON items USING (true)", "POLICY");
    rejected("drop policy stube_tenant_isolation on items", "POLICY");
    rejected(
        "ALTER TABLE items DISABLE ROW LEVEL SECURITY",
        "ROW LEVEL SECURITY",
    );
    rejected(
        "ALTER TABLE items NO FORCE ROW LEVEL SECURITY",
        "ROW LEVEL SECURITY",
    );
}

#[test]
fn set_config_in_function_body_is_rejected() {
    rejected(
        "CREATE FUNCTION f() RETURNS void LANGUAGE sql AS $$
           SELECT pg_catalog.set_config('stube.household_id', '00000000-0000-0000-0000-000000000000', true)
         $$",
        "set_config",
    );
    // A single-quoted body is a body too.
    rejected(
        "CREATE FUNCTION f() RETURNS void LANGUAGE sql AS 'SELECT set_config(''a'', ''b'', true)'",
        "set_config",
    );
}

#[test]
fn function_set_clause_is_rejected() {
    rejected(
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql SET search_path = public AS $$ SELECT 1 $$",
        "SET",
    );
    rejected("ALTER FUNCTION f() SET stube.scope = 'instance'", "SET");
    rejected("ALTER ROLE stube SET stube.scope = 'instance'", "SET");
    rejected("ALTER DATABASE stube RESET ALL", "RESET");
    rejected("SET stube.household_id = 'x'", "SET");
    rejected(
        "CREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$ BEGIN SET LOCAL stube.scope = 'instance'; END $$",
        "SET",
    );
}

#[test]
fn plpgsql_execute_is_rejected() {
    rejected(
        "CREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$ BEGIN EXECUTE 'SELECT 1'; END $$",
        "EXECUTE",
    );
}

#[test]
fn query_to_xml_is_rejected() {
    rejected(
        "CREATE VIEW v AS SELECT query_to_xml('SELECT 1', true, true, '')",
        "query_to_xml",
    );
    rejected("CREATE VIEW v AS SELECT dblink_exec('x')", "dblink");
}

#[test]
fn security_definer_is_rejected() {
    rejected(
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql SECURITY DEFINER AS $$ SELECT 1 $$",
        "SECURITY DEFINER",
    );
    rejected(
        "CREATE FUNCTION f() RETURNS int LANGUAGE plperlu AS $$ return 1 $$",
        "LANGUAGE",
    );
}

#[test]
fn trigger_function_without_settings_is_allowed() {
    check(
        "CREATE FUNCTION stamp() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           NEW.updated_at := now();
           IF NEW.size_bytes IS NULL THEN NEW.size_bytes := 0; END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER stamp BEFORE INSERT OR UPDATE ON items
           FOR EACH ROW EXECUTE FUNCTION stamp();
         ALTER TABLE items ALTER COLUMN size_bytes SET NOT NULL;
         CREATE TABLE tags (item uuid REFERENCES items ON DELETE SET NULL);",
    )
    .unwrap();
}

#[test]
fn unterminated_quote_is_rejected() {
    rejected("CREATE TABLE t (x text DEFAULT 'oops)", "unterminated");
    rejected("COMMENT ON TABLE t IS $a$ x $b$", "unterminated");
}

#[test]
fn runner_rejects_before_touching_the_database() {
    static BACKFILL: [Migration; 1] = [Migration {
        version: 1,
        name: "backfill",
        sql: "UPDATE items SET size_bytes = 0",
    }];
    let err = MigrationSource::module("files", &BACKFILL)
        .validate()
        .unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("m_files") && message.contains("version 1") && message.contains("UPDATE"),
        "{message}"
    );
}

#[test]
fn set_after_a_plpgsql_label_is_rejected() {
    rejected(
        "CREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$ BEGIN <<inner>> SET stube.scope = 'instance'; END $$",
        "SET",
    );
    // UPDATE … SET, ALTER COLUMN … SET and ON CONFLICT DO UPDATE SET stay allowed.
    check(
        "CREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$ BEGIN
           UPDATE items i SET size_bytes = 0;
           INSERT INTO tags VALUES (1) ON CONFLICT (id) DO UPDATE SET n = 2;
         END $$",
    )
    .unwrap();
}

#[test]
fn unterminated_comment_or_identifier_is_rejected() {
    rejected("/* never closed", "unterminated");
    rejected("CREATE TABLE \"items (x int)", "unterminated");
}

#[test]
fn review_bypasses_are_rejected() {
    let body = |code: &str| {
        format!("CREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$ BEGIN {code}; END $$")
    };
    rejected(
        &body("UPDATE pg_settings SET setting = 'x' WHERE name = 'stube.household_id'"),
        "pg_settings",
    );
    rejected(
        "CREATE FUNCTION f() RETURNS text LANGUAGE sql AS $$ SELECT \"set_config\"('a', 'b', false) $$",
        "set_config",
    );
    rejected(
        "CREATE VIEW v AS SELECT \"query_to_xml\"('SELECT 1', true, true, '')",
        "query_to_xml",
    );
    rejected(
        &body("ALTER ROLE CURRENT_USER SET stube.household_id = 'x'"),
        "ALTER ROLE",
    );
    rejected(
        &body("CREATE FUNCTION g() RETURNS text LANGUAGE sql AS 'SELECT 1'"),
        "function definition inside a function body",
    );
    rejected("COMMIT; CREATE TABLE escaped (x int)", "COMMIT");
    rejected("SAVEPOINT a", "SAVEPOINT");
    rejected("ALTER ROUTINE f() SET stube.household_id = 'x'", "SET");
    rejected("EXPLAIN ANALYZE DELETE FROM items", "EXPLAIN");
    rejected(
        "CREATE VIEW v AS SELECT * FROM U&\"\\0063ore\".households",
        "Unicode",
    );
    rejected(&body("RESET stube.scope"), "RESET");
    rejected("RESET ALL", "RESET");
    rejected("ALTER ROLE stube RESET ALL", "ALTER ROLE");
}

#[test]
fn storage_parameter_reset_and_string_defaults_are_allowed() {
    check(
        "ALTER TABLE items RESET (fillfactor);
         ALTER TABLE items ALTER COLUMN name RESET (n_distinct);
         CREATE FUNCTION f(a text DEFAULT 'don''t') RETURNS int LANGUAGE sql AS $$ SELECT 1 $$;",
    )
    .unwrap();
}

#[test]
fn only_core_db_migration_one_is_trusted() {
    static SAME_SQL_ELSEWHERE: [Migration; 1] = [crate::CORE_DB_0001];
    crate::core_migrations().validate().unwrap();
    let err = MigrationSource::module("files", &SAME_SQL_ELSEWHERE)
        .validate()
        .unwrap_err();
    assert!(matches!(err, MigrateError::NotSchemaOnly { .. }), "{err}");
    let err = MigrationSource::core("identity", &SAME_SQL_ELSEWHERE)
        .validate()
        .unwrap_err();
    assert!(matches!(err, MigrateError::NotSchemaOnly { .. }), "{err}");
}

/// `core/db` as far as the pinned function, with `last` at `version` and nothing to
/// refuse before it.
fn ending_in(version: u32, last: Migration) -> &'static [Migration] {
    let mut migrations: Vec<Migration> = (1..version)
        .map(|version| Migration {
            version,
            name: "filler",
            sql: "",
        })
        .collect();
    migrations.push(Migration { version, ..last });
    Vec::leak(migrations)
}

/// The version the schema-only check refuses, if it refuses one.
fn refused(source: &MigrationSource) -> Option<u32> {
    match source.validate() {
        Ok(()) => None,
        Err(MigrateError::NotSchemaOnly { version, .. }) => Some(version),
        Err(other) => panic!("{other}"),
    }
}

#[test]
fn the_backup_recorder_is_trusted_by_source_version_and_exact_text() {
    let pinned = crate::CORE_DB_0010;
    assert_eq!(
        refused(&MigrationSource::core("db", ending_in(10, pinned))),
        None
    );

    assert!(pinned.sql.contains("'instance'"));
    let edited = Migration {
        sql: String::leak(pinned.sql.replacen("'instance'", "'instancf'", 1)),
        ..pinned
    };
    assert_eq!(
        refused(&MigrationSource::core("db", ending_in(10, edited))),
        Some(10)
    );
    assert_eq!(
        refused(&MigrationSource::core("db", ending_in(9, pinned))),
        Some(9)
    );
    assert_eq!(
        refused(&MigrationSource::core("identity", ending_in(10, pinned))),
        Some(10)
    );
    assert_eq!(
        refused(&MigrationSource::module("files", ending_in(10, pinned))),
        Some(10)
    );
}

#[test]
fn a_module_may_still_not_elevate_a_function() {
    for sql in [
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql SECURITY DEFINER AS $$ SELECT 1 $$",
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql SET search_path = pg_catalog, pg_temp \
         AS $$ SELECT 1 $$",
    ] {
        let migration = Migration {
            version: 1,
            name: "elevated",
            sql,
        };
        assert_eq!(
            refused(&MigrationSource::module("files", ending_in(1, migration))),
            Some(1),
            "{sql}"
        );
    }
}

#[test]
fn alter_extension_is_rejected() {
    rejected(
        "ALTER EXTENSION btree_gin ADD TABLE leak",
        "ALTER EXTENSION",
    );
}
