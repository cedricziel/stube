-- A calendar that follows an address, and the requests that asked for a read. The
-- calendar stays an added calendar in `calendars`. No existing row is touched.
-- Rollback: restore the backup made before the upgrade and start the previous binary,
-- which refuses this newer schema. Export subscriptions first, because it cannot read
-- them.
CREATE TABLE subscriptions (
    household_id uuid NOT NULL,
    calendar_id uuid NOT NULL,
    address bytea,            -- sealed. null: nobody's address is there
    asked_at timestamptz NOT NULL DEFAULT now(), -- since when this address is to be read
    attempt uuid,             -- the read that may store its result
    attempted_at timestamptz,
    refreshed_at timestamptz, -- the last success
    problem text,             -- one of the fixed reasons. null: none
    answered_by bytea,        -- sealed. the server of the last answer, if another one
    skipped integer NOT NULL DEFAULT 0,  -- events that could not be read
    withheld integer NOT NULL DEFAULT 0, -- private events, of which nothing is kept
    PRIMARY KEY (household_id, calendar_id),
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('subscriptions');
-- When a person asked for a read, for the limit of an hour. It hangs on their private
-- calendar and not on the subscription, so that deleting one gives nothing back.
CREATE TABLE subscription_requests (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    private_id uuid NOT NULL,
    asked_at timestamptz NOT NULL,
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, private_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
CREATE INDEX subscription_requests_recent
    ON subscription_requests (household_id, private_id, asked_at);
SELECT core.enable_tenant_isolation('subscription_requests');

-- When a calendar loses its owner, its subscription forgets the old feed at once, also while
-- Calendar is switched off. Taking a calendar over calls the same reset again.
CREATE FUNCTION forget_ownerless_subscription() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE m_calendar.subscriptions
    SET address=NULL,attempt=NULL,answered_by=NULL,problem=NULL,skipped=0,withheld=0
    WHERE household_id=NEW.household_id AND calendar_id=NEW.id;
    RETURN NEW;
END $$;
CREATE TRIGGER calendars_forget_ownerless_subscription
AFTER UPDATE OF account_id ON calendars
FOR EACH ROW WHEN (OLD.account_id IS NOT NULL AND NEW.account_id IS NULL)
EXECUTE FUNCTION forget_ownerless_subscription();
