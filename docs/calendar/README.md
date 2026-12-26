# Check a weekly pickup on two phones

These synthetic files let you try your calendar apps before connecting them
to Stube. Each contains the entire series. Importing a file makes a local
copy and cannot test synchronization.

## Try an import today

Use disposable calendars and test accounts only. Set one calendar app to
Europe/Berlin and the second to America/New_York. Use each app's calendar
import, or its account's web import if the phone cannot open .ics files.

1. Save [pickup.ics](pickup.ics) and import it into an empty test calendar
   on each account. Find **Practice pickup** on March 21, 2027. Compare all
   three half-hour events with the original columns below.
2. Import [pickup-moved.ics](pickup-moved.ics) into **different empty calendars**.
   Hide the first copies. Both files reuse the same event identifier, so
   importing over the original may skip or duplicate the change.
3. Check that March 28 appears once at the new time. Berlin starts summer
   time that morning. New York has already changed clocks.

| Sunday in 2027 | Berlin original | New York original | Berlin edited | New York edited |
| --- | --- | --- | --- | --- |
| March 21 | 09:00 | 04:00 | 09:00 | 04:00 |
| March 28 | 09:00 | 03:00 | 11:00 | 05:00 |
| April 4 | 09:00 | 03:00 | 09:00 | 03:00 |

To reproduce the file check from the repository root, run
`uv run docs/calendar/test_pickup.py`. This expands both files with an
independent reader. It does not exercise a phone or contact a Stube server.

## Two-phone acceptance check with the optional module

Use fresh test calendars. Connect two separate test members of the same
household on the two phones. Keep the display zones above.

1. Add a synthetic private appointment to A's personal calendar. Import only
   the original pickup into the shared calendar on A. Refresh B and check
   the original columns. Stop if B sees the private appointment.
2. On A in Berlin edit **only this occurrence** on March 28 to 11:00–11:30.
   Refresh B without importing another file. Check the edited columns,
   then refresh again and check for duplicates.
3. Export the series, import it into an empty independent calendar and check
   the edited columns again. Confirm no private appointment was exported.
4. Record the server revision, phone OS and app versions, zones and pass or
   failure per step. Omit credentials and calendar contents. Remove the test
   calendars and revoke the test app passwords.

## Check a file before sharing

Run the local format check from the repository root with Rust installed.

```sh
cargo run --quiet -p stube-ical --example check-series < docs/calendar/pickup-moved.ics
```

The check reads standard input, leaves the file untouched and sends no event
data to a server. A successful check means the file fits this first profile.
Read the event details yourself before sharing. A title can still be private.

The reader accepts UTF-8 with CRLF endings up to 1 MiB. Use the examples as
templates. Include one time zone, a weekly event with a count of 1–520 and
at most one moved occurrence in the same zone. Extra properties, alarms,
attendees, private classifications and additional series are rejected. A
calendar app may export a valid file outside this narrow profile. Keep the
original and avoid deleting fields to force an import.

## Import and export through the optional module

Build the server with `cargo build -p stube --features calendar`. Enable
Calendar for the test household. GET `/api/calendar/v1/events` or call
`calendar_list_events` with `{}` to find shared series with calendar:read.
Both return `ids` in ascending UUID order. Use the full global ID for MCP
and its last UUID segment for REST. Guests cannot list or open series.

A member can PUT JSON with an `ical` string
to `/api/calendar/v1/events/{id}` using a fresh UUIDv7. Without an If-Match
header this only creates. Keep the quoted `etag` from the response and send
it as If-Match when replacing the series. Use a fresh Idempotency-Key for
each change and reuse it only to retry that same change. GET returns the
original `ical` and current `etag`. A 412 means refresh before editing again.

The corresponding MCP tools are `calendar_get_event` and `calendar_put_event`.
Pass `stube:calendar:event:{id}` as `id` and the quoted revision as `if_match`
when replacing. Both interfaces require calendar:read for export and
calendar:write for import. Every member can see the shared event.

## Connect a test account

Use HTTPS and a separate household member account for each client. In
**Settings → App passwords and tokens → Create app password**, select only
**Calendar** and create a different password for each device. Use the
member's username and this password in the client's CalDAV account setup.
Start at the server's HTTPS address or specify `/dav/calendar/` with the
trailing slash. Select **Household**. Leave the personal calendar as the
default and decline any prompt to merge or upload existing calendars.

Discovery and collection refresh use CalDAV protocol requests. Their
`ParityExemption` covers client negotiation only. Event content has the
REST and MCP counterparts above. Guests cannot browse the collection.

Refresh uses full ETag listings and whole-event calendar-multiget or
calendar-query with a VCALENDAR filter and optional VEVENT child. Clients
requiring time-range filters, partial components or incremental sync are
unsupported. Requests use absolute paths inside the household collection.
Each XML request is limited to 4 KiB, multiget to 64 paths and reports to
2,000 entries and 8 MiB of calendar content. Fetch larger sets in batches.

## Save one change and refresh

A CalDAV client creates a resource such as `/dav/calendar/household/pickup.ics`
with `PUT`, `Content-Type: text/calendar` and `If-None-Match: *`. For an edit,
send the whole series with the same UID and the latest quoted ETag in
`If-Match`. After a 412, fetch the current series and reconcile changes
before saving. A 428 means a required condition is missing or unsupported.
At 2,000 series the household can still edit and refresh existing entries,
but a new series returns 507. This first version has no DAV delete operation.

Run `cargo test -p stube --test calendar` with the test database configured.
Two synthetic members use different app passwords. The test rejects a file
containing a second, private appointment, moves only the March 28 pickup,
checks both refresh methods and reimports the exact export into a fresh
household. Run `uv run docs/calendar/test_pickup.py` to expand the same bytes
in both zones. These checks cover HTTP clients and an independent file reader.
Compatibility with specific phone apps still needs the two-phone check above.

## Find a pickup on the web

Build the web workspace with `make web` before compiling the Calendar feature.
When Calendar is enabled, choose **Calendar**. The agenda lists ten shared
series at a time, newest IDs first. Use **Older series** for the next group.
Use **Later occurrences** and **Earlier occurrences** to page through 40
pickups at a time. Titles over 120 characters appear shortened. The shared
calendar keeps the full title.
Times use the device's time zone. **Refresh** starts over with current access.
Personal calendars on your device stay separate.

### Share a weekly event

Choose **New event**, enter a title, date and start and end times in 24-hour
format. Check the time zone before saving. Choose Berlin, New York or UTC
and enter 2 to 52 weekly occurrences. **Share with household** makes the
series visible and editable by household members except guests. If the
connection drops, **Retry save** sends the same request again.

### Change a pickup

Choose **Move** under the occurrence you want to change. Edit the date or
times in the event's time zone and select **Move this occurrence**. Refresh
the other client. If a newer revision wins, refresh and check it before
editing again. The supported profile allows one exception per series. Once
moved, only that occurrence can move again. Imported overnight events or
times with seconds remain view-only in this editor.

### Check the same pickup in Hub

Open **Calendar** in Hub. If you signed in before Calendar became available,
sign out and sign back in to authorize it. The agenda stays in the app.

On web, create three weekly Berlin pickups starting March 21, 2027 at 09:00.
Open Hub in New York. Move the middle pickup to 11:00 Berlin time in Hub,
refresh on web and compare both displays with the drill above. Revoke the
second account's access and refresh. No pickup should remain. Record the
client versions and results with synthetic data only. The Chromium test
uses Hub's host page with a simulated platform bridge. The physical phone
trial remains outstanding.
