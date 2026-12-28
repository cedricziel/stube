# /// script
# requires-python = ">=3.11"
# dependencies = ["icalendar==7.3.3", "recurring-ical-events==3.10.3"]
# ///
"""Expand the portable examples with a reader independent of Stube."""

from datetime import date
from pathlib import Path
import unittest
from zoneinfo import ZoneInfo

from icalendar import Calendar
import recurring_ical_events


class Pickup(unittest.TestCase):
    def test_pickup_in_both_zones(self):
        for name, berlin, new_york in [
            ("pickup", "09:00", "03:00"),
            ("pickup-moved", "11:00", "05:00"),
        ]:
            with self.subTest(name=name):
                data = Path(__file__).with_name(name + ".ics").read_bytes()
                calendar = Calendar.from_ical(data)
                events = recurring_ical_events.of(calendar).between(
                    date(2027, 3, 1), date(2027, 5, 1)
                )
                self.assertEqual({str(e["UID"]) for e in events}, {"pickup@example.invalid"})
                for zone, middle, last in [
                    ("Europe/Berlin", berlin, "09:00"),
                    ("America/New_York", new_york, "03:00"),
                ]:
                    starts = sorted(
                        e.start.astimezone(ZoneInfo(zone)).strftime("%m-%d %H:%M")
                        for e in events
                    )
                    first = "09:00" if zone == "Europe/Berlin" else "04:00"
                    self.assertEqual(starts, [
                        f"03-21 {first}", f"03-28 {middle}", f"04-04 {last}"
                    ])


if __name__ == "__main__":
    unittest.main()
