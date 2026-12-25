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

## Two-phone acceptance check once CalDAV is available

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
