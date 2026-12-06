import importlib.util
import os
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("upgrade_database", Path(__file__).resolve().parents[1] / "scripts" / "upgrade_database.py")
upgrade = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(upgrade)


class BackupTests(unittest.TestCase):
    def test_sqlite_online_backup_includes_committed_wal(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root)
            source = sqlite3.connect(base / "data.db")
            source.execute("PRAGMA journal_mode=WAL")
            source.execute("CREATE TABLE fixture (value TEXT)")
            source.execute("INSERT INTO fixture VALUES ('committed')")
            source.commit()
            self.assertTrue((base / "data.db-wal").exists())
            details = {"Config": {"Env": ["DATABASE_URL=sqlite:///app/data/data.db"], "WorkingDir": "/app"},
                       "Mounts": [{"Destination": "/app/data", "Source": root, "Type": "bind"}]}
            try:
                with patch.object(upgrade, "inspect", return_value=details), patch.object(sys, "argv", ["backup", "backup", "fixture", str(base / "backups")]):
                    upgrade.main()
                backup = next((base / "backups").glob("*.sqlite"))
                if os.name == "posix":
                    self.assertEqual(backup.stat().st_mode & 0o777, 0o600)
                result = sqlite3.connect(backup)
                try:
                    self.assertEqual(result.execute("SELECT value FROM fixture").fetchone()[0], "committed")
                finally:
                    result.close()
            finally:
                source.close()

    def test_pg_credentials_are_passed_in_environment_and_ca_is_mapped(self):
        with tempfile.TemporaryDirectory() as root:
            ca = Path(root) / "ca.crt"
            ca.write_text("fixture")
            details = {"Config": {"Env": ["DATABASE_URL=postgresql://bot:secret%40test@db.example:5432/app?sslmode=verify-full&sslrootcert=/run/secrets/ca.crt"]},
                       "Mounts": [{"Destination": "/run/secrets/ca.crt", "Source": str(ca), "Type": "bind"}]}
            calls = []
            class Result:
                returncode = 0
            def run(command, **kwargs):
                calls.append((command, kwargs))
                if command == ["pg_dump", "--format=custom"]:
                    kwargs["stdout"].write(b"fixture-dump")
                return Result()
            with patch.object(upgrade, "inspect", return_value=details), patch.object(upgrade.shutil, "which", return_value="/usr/bin/pg_dump"), patch.object(upgrade.subprocess, "run", side_effect=run), patch.object(sys, "argv", ["backup", "backup", "fixture", str(Path(root) / "backups")]):
                upgrade.main()
            command, params = calls[-1]
            self.assertEqual(command, ["pg_dump", "--format=custom"])
            self.assertEqual(params["env"]["PGPASSWORD"], "secret@test")
            self.assertEqual(params["env"]["PGSSLROOTCERT"], str(ca))
            self.assertNotIn("secret", repr(command))
            self.assertEqual(next((Path(root) / "backups").glob("*.dump")).read_bytes(), b"fixture-dump")

    def test_container_only_database_is_rejected(self):
        details = {"Config": {"Env": ["DATABASE_URL=sqlite:///unknown/db.sqlite"]}, "Mounts": []}
        with tempfile.TemporaryDirectory() as root, patch.object(upgrade, "inspect", return_value=details), patch.object(sys, "argv", ["backup", "preflight", "fixture", root]):
            with self.assertRaisesRegex(RuntimeError, "persistent Docker mount"):
                upgrade.main()

    def test_pg_preflight_checks_server_before_stop(self):
        details = {"Config": {"Env": ["DATABASE_URL=postgresql://user:pw@db:5432/app?sslmode=disable"]}, "Mounts": []}
        class Result:
            def __init__(self, code): self.returncode = code
        def run(command, **kwargs):
            return Result(1 if "--schema-only" in command else 0)
        with tempfile.TemporaryDirectory() as root, patch.object(upgrade, "inspect", return_value=details), patch.object(upgrade.shutil, "which", return_value="/usr/bin/pg_dump"), patch.object(upgrade.subprocess, "run", side_effect=run), patch.object(sys, "argv", ["backup", "preflight", "fixture", root]):
            with self.assertRaisesRegex(RuntimeError, "preflight failed"):
                upgrade.main()


if __name__ == "__main__":
    unittest.main()
