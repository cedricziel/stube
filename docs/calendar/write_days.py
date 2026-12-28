# /// script
# requires-python = ">=3.11"
# dependencies = ["icalendar==7.3.3", "recurring-ical-events==3.10.3"]
# ///
"""Write the days of each sample event with a reader independent of Stube.

`stube-ical` must find the same days. Run it again after changing a sample:
`uv run docs/calendar/write_days.py`. With `--check` it only compares.
"""

from datetime import UTC, date, datetime
from pathlib import Path
import re
import sys
from zoneinfo import ZoneInfo

from icalendar import Calendar
import recurring_ical_events

SAMPLES = Path(__file__).with_name("samples")
HERE = ZoneInfo("Europe/Berlin")
FROM, TO = date(2027, 3, 1), date(2027, 5, 1)


def moment(value):
    if not isinstance(value, datetime):
        return value.isoformat()
    # A time without a zone happens at that time wherever the reader is.
    return (value if value.tzinfo else value.replace(tzinfo=HERE)).astimezone(UTC).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )


def days():
    lines = [f"# {FROM} to {TO}, read in {HERE}: sample, start, end, title"]
    for path in sorted(SAMPLES.glob("*.ics")):
        data = path.read_bytes()
        if path.stem.startswith("made-"):
            # Stube wrote these. Under a name that nobody knows, only the definition counts.
            data = re.sub(rb"(TZID[=:])[A-Za-z/_]+", rb"\1" + path.stem.encode(), data)
        calendar = Calendar.from_ical(data)
        start, end = (datetime(d.year, d.month, d.day, tzinfo=HERE) for d in (FROM, TO))
        found = recurring_ical_events.of(calendar).between(start, end)
        rows = sorted((moment(e.start), moment(e.end), str(e["SUMMARY"])) for e in found)
        lines += ["\t".join((path.stem, *row)) for row in rows]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    target = SAMPLES / "days.tsv"
    if "--check" in sys.argv:
        sys.exit(target.read_text() != days())
    target.write_text(days())
