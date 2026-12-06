-- When a Client ID Metadata Document client was last resolved, for
-- least-recently-used eviction; `last_used_at` keeps meaning "obtained a
-- token".
ALTER TABLE oauth_clients ADD COLUMN resolved_at timestamptz;
