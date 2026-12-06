-- core/db migration 1: household isolation helpers and core.households.
-- The only migration allowed to define the helpers and write policies; the
-- runner exempts it from the schema-only check by source, version and text.

CREATE FUNCTION core.current_household() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
  AS $$ SELECT nullif(current_setting('stube.household_id', true), '')::uuid $$;

CREATE FUNCTION core.in_instance_scope() RETURNS boolean LANGUAGE sql STABLE PARALLEL SAFE
  AS $$ SELECT coalesce(current_setting('stube.scope', true), '') = 'instance' $$;

CREATE FUNCTION core.enable_tenant_isolation(tbl regclass) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  PERFORM core.require_own_schema(tbl);
  EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tbl);
  EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', tbl);
  EXECUTE format('CREATE POLICY stube_tenant_isolation ON %s '
                 'USING (household_id = core.current_household()) '
                 'WITH CHECK (household_id = core.current_household())', tbl);
END $$;

-- The helpers only touch tables in the running migration's own schema, the
-- first on its search_path, so no migration can add policies elsewhere.
CREATE FUNCTION core.require_own_schema(tbl regclass) RETURNS void LANGUAGE plpgsql STABLE AS $$
BEGIN
  IF (SELECT relnamespace FROM pg_class WHERE oid = tbl)
     IS DISTINCT FROM to_regnamespace((current_schemas(false))[1]) THEN
    RAISE EXCEPTION 'table % is outside the migration''s schema %', tbl, (current_schemas(false))[1];
  END IF;
END $$;

-- cmds ⊆ {SELECT, INSERT, UPDATE, DELETE}; one policy per command, named
-- stube_instance_<cmd>, admitting rows only in instance scope.
CREATE FUNCTION core.enable_instance_scope(tbl regclass, cmds text[]) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
  cmd text;
BEGIN
  PERFORM core.require_own_schema(tbl);
  EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tbl);
  EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', tbl);
  FOREACH cmd IN ARRAY cmds LOOP
    CASE upper(cmd)
      WHEN 'SELECT', 'DELETE' THEN
        EXECUTE format('CREATE POLICY %I ON %s FOR %s USING (core.in_instance_scope())',
                       'stube_instance_' || lower(cmd), tbl, upper(cmd));
      WHEN 'INSERT' THEN
        EXECUTE format('CREATE POLICY %I ON %s FOR INSERT WITH CHECK (core.in_instance_scope())',
                       'stube_instance_insert', tbl);
      WHEN 'UPDATE' THEN
        EXECUTE format('CREATE POLICY %I ON %s FOR UPDATE USING (core.in_instance_scope()) '
                       'WITH CHECK (core.in_instance_scope())', 'stube_instance_update', tbl);
      ELSE
        RAISE EXCEPTION 'enable_instance_scope: unknown command %', cmd;
    END CASE;
  END LOOP;
END $$;

-- For core.households only: a household sees its own row, read-only.
CREATE FUNCTION core.enable_household_self(tbl regclass) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  PERFORM core.require_own_schema(tbl);
  EXECUTE format('CREATE POLICY stube_household_self ON %s FOR SELECT '
                 'USING (id = core.current_household())', tbl);
END $$;

CREATE TABLE core.households (
  id uuid PRIMARY KEY,
  name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 200),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);
SELECT core.enable_instance_scope('core.households', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_household_self('core.households');

-- Digests of the helper definitions, checked at every startup: a replaced
-- or overloaded helper refuses the start. Catalog fields, not the deparsed
-- definition, so the digest survives PostgreSQL upgrades; the startup check
-- (stube_db::invariants::HELPER_DIGEST) uses the same expression.
CREATE TABLE core.helper_digests (
  name text PRIMARY KEY,
  digest bytea NOT NULL
);
INSERT INTO core.helper_digests (name, digest)
  SELECT p.proname,
         sha256(convert_to(concat_ws('|', l.lanname, p.prosrc, p.proargtypes::text,
                p.prorettype::text, p.prosecdef::text, p.provolatile::text, p.proparallel::text,
                coalesce(array_to_string(p.proconfig, ','), '')), 'UTF8'))
  FROM pg_proc p
  JOIN pg_language l ON l.oid = p.prolang
  WHERE p.pronamespace = 'core'::regnamespace;
SELECT core.enable_instance_scope('core.helper_digests', ARRAY['SELECT']);
