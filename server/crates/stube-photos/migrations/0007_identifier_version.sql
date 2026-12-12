-- photos migration 7: the content version at which an asset's Live Photo content identifier was
-- last read. NULL means never read: assets extracted before migration 5 cannot say whether they
-- have no identifier or were never asked, and a header-only `photos.identify` job answers that
-- without re-deriving thumbnails. Schema only: no row is rewritten here. Forward-only; the
-- rollback is `ALTER TABLE m_photos.assets DROP COLUMN identifier_version`.
ALTER TABLE m_photos.assets ADD COLUMN identifier_version bigint;
