-- Instance-admin mutation replays use the nil household UUID as a disjoint keyspace.
-- Keep the existing instance SELECT/DELETE policies for sweeping and household purge,
-- but restrict writes to that reserved keyspace so instance transactions cannot alter
-- any household's replay records.
CREATE POLICY stube_instance_insert ON core.idempotency_keys FOR INSERT
  WITH CHECK (core.in_instance_scope() AND household_id = '00000000-0000-0000-0000-000000000000');
CREATE POLICY stube_instance_update ON core.idempotency_keys FOR UPDATE
  USING (core.in_instance_scope() AND household_id = '00000000-0000-0000-0000-000000000000')
  WITH CHECK (core.in_instance_scope() AND household_id = '00000000-0000-0000-0000-000000000000');
