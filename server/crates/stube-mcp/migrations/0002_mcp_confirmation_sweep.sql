-- The hourly sweep finds used confirmations by age, and row security lets a DELETE read
-- only rows a SELECT policy shows (mcp-host design D4). An older server ignores the policy,
-- so rolling back needs no step.
SELECT core.enable_instance_scope('core.mcp_confirmations', ARRAY['SELECT']);
