-- photos migration 5: the Live Photo content identifier an extraction read from a photo's
-- Apple MakerNote or a video's QuickTime metadata. Nullable: an asset without one, and every
-- row from before this migration until its next extraction, states none. Forward-only;
-- the rollback is `ALTER TABLE m_photos.assets DROP COLUMN content_identifier`.
ALTER TABLE m_photos.assets ADD COLUMN content_identifier text
    CHECK (content_identifier IS NULL OR char_length(content_identifier) BETWEEN 1 AND 64);
