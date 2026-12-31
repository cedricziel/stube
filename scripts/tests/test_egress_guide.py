from __future__ import annotations

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class EgressGuideTest(unittest.TestCase):
    def test_operator_guide_names_http_outbound_deny_for_containers(self) -> None:
        guide = (ROOT / "docs" / "sign-in-providers.md").read_text(encoding="utf-8")
        heading = "### When Stube runs in a container"
        self.assertIn(heading, guide)
        section = guide.split(heading, 1)[1].split("\n## ", 1)[0]
        self.assertIn("STUBE_HTTP_OUTBOUND__DENY=", section)
        self.assertIn("STUBE_IDENTITY__EGRESS_DENY=", section)
        self.assertIn(".env", section)
        self.assertNotIn("if you use sign-in providers", section)
        self.assertIn("even without sign-in providers", section)
        self.assertIn("description of an app that wants to connect", section)
        self.assertIn("somebody who is not signed in can choose that address", section)
        self.assertNotIn("\u2014", section)
        self.assertIn("older `compose.yaml`", section)
        self.assertIn("silently ignores", section)
        self.assertIn("new `compose.yaml`", section)
        self.assertIn("these two lines", section)
        self.assertIn("built-in ranges stay refused", section)
        self.assertIn("listed ones are not", section)
        self.assertIn("private, loopback, link-local and carrier-grade NAT", section)
        self.assertIn("networks the server itself sees", section)
        self.assertIn("two lists add", section)
        self.assertIn("public addresses of the home", section)
        self.assertIn("public IPv6", section)
        self.assertIn("internet provider", section)
        self.assertIn("/56", section)
        self.assertIn("ip -6 addr", section)
        self.assertIn("changes the prefix", section)
        self.assertIn("A new prefix is not refused until it is added", section)

    def test_shipped_compose_passes_outbound_deny_variables(self) -> None:
        compose = (ROOT / "deploy" / "compose" / "compose.yaml").read_text(encoding="utf-8")
        stube = compose.split("  stube:\n", 1)[1].split("\n  # Enable with", 1)[0]
        lines = [line.strip() for line in stube.splitlines()]
        for name in ("STUBE_HTTP_OUTBOUND__DENY", "STUBE_IDENTITY__EGRESS_DENY"):
            with self.subTest(name=name):
                self.assertEqual(
                    [line for line in lines if line.startswith(name)],
                    [f"{name}:"],
                    f"a default for {name} would replace the list in stube.toml",
                )

    def test_guide_snippet_matches_the_shipped_compose(self) -> None:
        guide = (ROOT / "docs" / "sign-in-providers.md").read_text(encoding="utf-8")
        self.assertIn(
            "```yaml\n"
            "      STUBE_HTTP_OUTBOUND__DENY:\n"
            "      STUBE_IDENTITY__EGRESS_DENY:\n"
            "```",
            guide,
        )


if __name__ == "__main__":
    unittest.main()
