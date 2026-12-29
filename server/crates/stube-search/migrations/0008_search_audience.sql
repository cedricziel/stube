-- core/search migration 8: the collection that decides who finds a document
-- (search-everywhere D1).
--
-- A document of a source with an audience names a collection of its module, such as a
-- calendar. Every query compares it with the collections the caller may view. A document
-- without one belongs to a source whose objects have access rules of their own.
--
-- A tombstone with `collection` stands for all documents of a removed collection. It stays
-- until the collection is restored, or goes with its module or household.
--
-- Rollback: restore the backup made before the upgrade. An older server knows no audience
-- and must not read documents that have one.

ALTER TABLE core.search_pending
  ADD COLUMN audience_kind text,
  ADD COLUMN audience_id   uuid,
  ADD CONSTRAINT search_pending_audience CHECK ((audience_kind IS NULL) = (audience_id IS NULL));

ALTER TABLE core.search_documents
  ADD COLUMN audience_kind text,
  ADD COLUMN audience_id   uuid,
  ADD CONSTRAINT search_documents_audience CHECK ((audience_kind IS NULL) = (audience_id IS NULL));

ALTER TABLE core.search_tombstones
  ADD COLUMN collection boolean NOT NULL DEFAULT false;

CREATE INDEX search_pending_audience ON core.search_pending (household_id, audience_id)
  WHERE audience_id IS NOT NULL;
CREATE INDEX search_documents_audience ON core.search_documents (household_id, audience_id)
  WHERE audience_id IS NOT NULL;
