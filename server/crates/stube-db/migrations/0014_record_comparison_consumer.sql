-- core/db migration 14: bind private comparison crossing receipts to the
-- registered subscriber that consumes them (household-workflows D3, G10).
-- Nullable so bindings written before the consumer registry remain
-- inaccessible: only an exact non-null consumer can claim a receipt.
-- Rollback: disable comparison subscriptions and drain delivery workers, then
-- `ALTER TABLE core.record_comparisons DROP COLUMN consumer;`. Dropping the
-- column discards consumer bindings; restore the pre-upgrade backup and start
-- the previous binary if bindings or receipts must be retained.
ALTER TABLE record_comparisons ADD COLUMN consumer text;
