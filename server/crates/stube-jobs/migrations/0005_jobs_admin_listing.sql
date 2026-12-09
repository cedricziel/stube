-- Household job history is ordered by id, so bound page reads by household and state.
DROP INDEX core.jobs_admin;
CREATE INDEX jobs_admin_list ON core.jobs (household_id, id DESC);
CREATE INDEX jobs_admin_state_list ON core.jobs (household_id, state, id DESC);
