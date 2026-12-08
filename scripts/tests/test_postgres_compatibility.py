import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CI = ROOT / ".github/workflows/ci.yml"
FIXTURE = ROOT / "scripts/postgres-compatibility/seed.sql"
RESTORE = ROOT / "scripts/postgres-compatibility/restore.sh"


class PostgresCompatibilityTests(unittest.TestCase):
    def test_ci_pins_multiarch_pg16_and_pg19_images(self):
        workflow = CI.read_text()
        images = (
            "pgvector/pgvector:0.8.7-pg16-trixie@sha256:c28c0b700f3f1b5eec14082b31ad6e7c8a566d14386323609c615315e7c0ffc8",
            "pgvector/pgvector:0.8.7-pg19-trixie@sha256:ace863afa68a13560603dc7366fad0adb4f5ddd0a21c8f06418195f32e03fa08",
        )
        for image in images:
            self.assertIn(image, workflow)
        restore_job = workflow.split("  postgres-restore:", 1)[1].split("\n  architecture:", 1)[0]
        self.assertIn("make postgres-compatibility-check", restore_job)
        self.assertIn("STUBE_POSTGRES_COMPATIBILITY_FAIL_AFTER_SEED=1", restore_job)
        self.assertIn(images[1], RESTORE.read_text())

    def test_seed_fixture_covers_two_households_and_database_records(self):
        fixture = FIXTURE.read_text()

        household_insert = re.search(
            r"INSERT INTO core\.households \(id, name\) VALUES(.*?);", fixture, re.DOTALL
        )
        self.assertIsNotNone(household_insert)
        household_ids = re.findall(
            r"'([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})'",
            household_insert.group(1),
        )
        self.assertGreaterEqual(len(set(household_ids)), 2)
        tables = (
            "core.blobs",
            "core.blob_refs",
            "core.search_documents",
            "core.search_embeddings",
            "core.jobs",
        )
        for table in tables:
            self.assertIn(f"INSERT INTO {table}", fixture)
        self.assertIn("::vector", fixture)

    def test_restore_checks_tenant_specific_rows_and_denies_other_ids(self):
        restore = RESTORE.read_text()
        for marker in (
            "--no-comments --exit-on-error",
            "owner_id = :'own_object'",
            "owner_id = :'other_object'",
            "title = :'own_title' AND body = :'own_body'",
            "object_id = :'other_object'",
            "embedding = :'own_vector'::vector",
            "id = :'own_job'",
            "id = :'other_job'",
            '"$compat_app_role|1|0|1|0|1|0|1|0|1|0"',
        ):
            self.assertIn(marker, restore)
