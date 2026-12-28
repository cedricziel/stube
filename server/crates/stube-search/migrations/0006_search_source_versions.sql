-- core/search migration 6: the document version each household's index holds per type
-- (search-source-versions).
--
-- A search source declares the version of its documents (`SearchSource::version`). A row
-- here says up to which version a household's documents of a type were built or rebuilt.
-- When a source declares a higher version, the recurring job `core.search-versions` starts
-- one reindex of that type for the household and records the new version in the same
-- transaction, so nothing repeats after a restart or a failed run.
--
-- Rollback: DROP TABLE core.search_source_versions; the next upgrade then treats every
-- household as one that never recorded a version (documents present, version 1).

CREATE TABLE core.search_source_versions (
  household_id uuid    NOT NULL,
  kind         text    NOT NULL,
  version      integer NOT NULL CHECK (version >= 1),
  PRIMARY KEY (household_id, kind)
);

SELECT core.enable_tenant_isolation('core.search_source_versions'::regclass),
       core.enable_instance_scope('core.search_source_versions'::regclass, ARRAY['SELECT', 'DELETE']);
