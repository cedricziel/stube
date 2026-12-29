-- The language a person reads Stube in (interface-language design.md, D1): a BCP 47 tag, or
-- NULL to follow each device. The server checks the tags it knows, so there is no CHECK and
-- a new language needs no migration. Quoted: the migration check reads the bare word as the
-- LANGUAGE of a function.
-- Rollback: an older server refuses to start on a database with this migration;
-- restore the backup taken before the upgrade.

ALTER TABLE accounts ADD COLUMN "language" text;
