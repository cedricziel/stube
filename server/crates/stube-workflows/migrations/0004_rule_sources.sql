-- Rollback: disable Workflows subscriptions and drain workers, turn Workflows
-- off, then run the rollback SQL in one transaction as the migration owner. It
-- drops the rules that version 3 cannot hold (those without a binding or
-- approved scopes), with their runs and owner tuples; restore the pre-upgrade
-- backup first if those rules must be kept. The previous binary refuses to
-- start while version 4 is recorded.
-- ROLLBACK SQL BEGIN
-- ALTER TABLE m_workflows.runs NO FORCE ROW LEVEL SECURITY;
-- ALTER TABLE m_workflows.rules NO FORCE ROW LEVEL SECURITY;
-- ALTER TABLE core.authz_tuples NO FORCE ROW LEVEL SECURITY;
-- ALTER TABLE core.authz_revisions NO FORCE ROW LEVEL SECURITY;
-- DELETE FROM core.authz_tuples t
--  USING m_workflows.rules r
--  WHERE t.object_type = 'workflows/rule'
--    AND t.household_id = r.household_id AND t.object_id = r.id
--    AND (r.binding_id IS NULL OR cardinality(r.approved_scopes) = 0);
-- DELETE FROM m_workflows.runs u
--  USING m_workflows.rules r
--  WHERE u.household_id = r.household_id AND u.rule_id = r.id
--    AND (r.binding_id IS NULL OR cardinality(r.approved_scopes) = 0);
-- DELETE FROM m_workflows.rules
--  WHERE binding_id IS NULL OR cardinality(approved_scopes) = 0;
-- ALTER TABLE core.authz_revisions FORCE ROW LEVEL SECURITY;
-- ALTER TABLE core.authz_tuples FORCE ROW LEVEL SECURITY;
-- ALTER TABLE m_workflows.rules FORCE ROW LEVEL SECURITY;
-- ALTER TABLE m_workflows.runs FORCE ROW LEVEL SECURITY;
-- ALTER TABLE m_workflows.rules DROP CONSTRAINT rules_source_check;
-- ALTER TABLE m_workflows.rules DROP COLUMN minimum_field_id;
-- ALTER TABLE m_workflows.rules DROP COLUMN stock_field_id;
-- ALTER TABLE m_workflows.rules DROP COLUMN row_id;
-- ALTER TABLE m_workflows.rules DROP COLUMN collection_id;
-- ALTER TABLE m_workflows.rules DROP CONSTRAINT rules_approved_scopes_check;
-- ALTER TABLE m_workflows.rules ADD CONSTRAINT rules_approved_scopes_check
--   CHECK (cardinality(approved_scopes) > 0);
-- ALTER TABLE m_workflows.rules ALTER COLUMN enabled SET DEFAULT true;
-- ALTER TABLE m_workflows.rules ALTER COLUMN binding_id SET NOT NULL;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'm_workflows' AND version = 4;
-- ROLLBACK SQL END
ALTER TABLE rules ALTER COLUMN binding_id DROP NOT NULL;
ALTER TABLE rules ALTER COLUMN enabled SET DEFAULT false;
ALTER TABLE rules DROP CONSTRAINT rules_approved_scopes_check;
ALTER TABLE rules ADD CONSTRAINT rules_approved_scopes_check
    CHECK (NOT enabled OR cardinality(approved_scopes) > 0);
ALTER TABLE rules
    ADD COLUMN collection_id text,
    ADD COLUMN row_id text,
    ADD COLUMN stock_field_id text,
    ADD COLUMN minimum_field_id text;
ALTER TABLE rules ADD CONSTRAINT rules_source_check CHECK (
    (NOT enabled OR binding_id IS NOT NULL)
    AND (
        (
            collection_id IS NULL
            AND row_id IS NULL
            AND stock_field_id IS NULL
            AND minimum_field_id IS NULL
        )
        OR (
            collection_id IS NOT NULL
            AND row_id IS NOT NULL
            AND stock_field_id IS NOT NULL
            AND minimum_field_id IS NOT NULL
            AND collection_id LIKE 'stube:%' AND char_length(collection_id) <= 200
            AND row_id LIKE 'stube:%' AND char_length(row_id) <= 200
            AND stock_field_id LIKE 'stube:%' AND char_length(stock_field_id) <= 200
            AND minimum_field_id LIKE 'stube:%' AND char_length(minimum_field_id) <= 200
        )
    )
);
