-- core/identity migration 3: fixed-window failure counters for brute-force
-- throttling (design.md §7), keyed by scope (e.g. `login:username`) and key.

CREATE TABLE rate_limits (
  scope text,
  key text,
  window_start timestamptz NOT NULL,
  count int NOT NULL,
  PRIMARY KEY (scope, key)
);
SELECT core.enable_instance_scope('rate_limits', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
