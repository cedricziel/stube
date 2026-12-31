"""Every text on the Watch has a German one, and the Watch app carries the file."""

import re
import unittest
from pathlib import Path

IOS = Path(__file__).resolve().parents[2] / "clients/apps/general/ios"
WATCH = IOS / "Watch"
GERMAN = WATCH / "de.lproj/Localizable.strings"
LITERAL = re.compile(r'"((?:\\\((?:[^()]|\([^()]*\))*\)|\\.|[^"\\])*)"')
VALUE = re.compile(r"\\\(((?:[^()]|\([^()]*\))*)\)")
ENTRY = re.compile(r'^"(.+)" = "(.+)";$', re.M)
# Swift reads these from the bundle or passes them on; nobody sees them.
INTERNAL = {"CFBundleShortVersionString", "CFBundleVersion"}


def key(literal):
    """The key SwiftUI looks up: a count is an Int, everything else a string."""
    return VALUE.sub(lambda m: "%lld" if m[1].endswith(".count") else "%@", literal)


def shown_texts():
    texts = set()
    for source in WATCH.glob("*.swift"):
        for literal in LITERAL.findall(source.read_text()):
            if literal[:1].isupper() and literal not in INTERNAL:
                texts.add(key(literal))
    return texts


class WatchTextsTest(unittest.TestCase):
    def test_watch_texts_are_german(self):
        german = dict(ENTRY.findall(GERMAN.read_text()))
        shown = shown_texts()
        self.assertIn("To do · %lld", shown)
        self.assertEqual(shown, set(german))
        for english, text in german.items():
            self.assertEqual(
                re.findall(r"%\w+|%@", english), re.findall(r"%\w+|%@", text), english
            )
            self.assertNotRegex(text, r"\b([Dd](u|ir|ich|ein\w*)|Sie|Ihr\w*|Ihnen)\b")

    def test_watch_target_carries_german(self):
        project = (IOS / "Runner.xcodeproj/project.pbxproj").read_text()
        resources = project.split("ABC261800000000000000005 /* Resources */ = {", 1)[1]
        self.assertIn("Localizable.strings in Resources", resources.split("};", 1)[0])


if __name__ == "__main__":
    unittest.main()
