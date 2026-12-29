-- The order of names in a folder listing: numbers by their value, so `Scan 2` comes before
-- `Scan 10`, and letters with accents beside those without. The window sorts short folders the
-- same way. No index uses it, so a newer ICU library needs no reindex.
-- Rollback: run the previous binary, then drop the collation.
CREATE COLLATION natural_names (provider = icu, locale = 'und-u-kn');
