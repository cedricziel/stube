-- How the account authenticated (the ID token's `amr`), carried from the
-- browser session onto the authorization code and from there onto the
-- refresh family, so ID tokens issued at code exchange and at refresh name
-- it after the session itself has ended.
ALTER TABLE authorization_codes ADD COLUMN amr text[] NOT NULL DEFAULT '{}';
ALTER TABLE refresh_families ADD COLUMN amr text[] NOT NULL DEFAULT '{}';
