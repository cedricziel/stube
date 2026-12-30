-- core/search migration 9: a run that a person starts and one that the core starts may be
-- active for the same scope at the same time (search-source-versions).
--
-- One active run per scope stays the rule among the runs of people, and among those of the
-- core, whose requester is the nil UUID.
--
-- Rollback: once no scope has two active runs, drop this index and create the one of
-- migration 1 again, on (household_id, coalesce(kind, '*')). The data is the same.

DROP INDEX core.search_reindex_active;
CREATE UNIQUE INDEX search_reindex_active ON core.search_reindex_runs
  (household_id, coalesce(kind, '*'), (requested_by = '00000000-0000-0000-0000-000000000000'))
  WHERE state IN ('queued', 'running');
