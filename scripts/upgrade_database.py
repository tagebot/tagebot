#!/usr/bin/env python3
"""Preflight or take a consistent backup of the running deployment's database.

The container is inspected directly so credentials never enter command arguments
or logs. The calling script stops the application before invoking `backup`.
"""
import datetime
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from urllib.parse import parse_qsl, unquote, urlsplit


def fail(message):
    raise RuntimeError(message)


def inspect(container):
    result = subprocess.run(["docker", "inspect", container], check=True, capture_output=True, text=True)
    return json.loads(result.stdout)[0]


def host_path(container_path, details):
    path = Path(container_path)
    if not path.is_absolute():
        path = Path(details["Config"].get("WorkingDir") or "/") / path
    for mount in sorted(details["Mounts"], key=lambda m: len(m["Destination"]), reverse=True):
        dest = Path(mount["Destination"])
        try:
            relative = path.relative_to(dest)
        except ValueError:
            continue
        if mount.get("Type") not in ("bind", "volume"):
            break
        return Path(mount["Source"]) / relative
    fail("Database or certificate is not on a persistent Docker mount")


def pg_env(url, details):
    parsed = urlsplit(url)
    if not parsed.hostname or not parsed.path or parsed.path == "/":
        fail("PostgreSQL DATABASE_URL must specify a host and database")
    env = dict(os.environ)
    for key in list(env):
        if key.startswith("PG"):
            del env[key]
    env.update(PGHOST=parsed.hostname, PGDATABASE=unquote(parsed.path[1:]), PGCONNECT_TIMEOUT="10")
    if parsed.port:
        env["PGPORT"] = str(parsed.port)
    if parsed.username:
        env["PGUSER"] = unquote(parsed.username)
    if parsed.password is not None:
        env["PGPASSWORD"] = unquote(parsed.password)
    allowed = {"sslmode": "PGSSLMODE", "sslrootcert": "PGSSLROOTCERT", "sslcert": "PGSSLCERT", "sslkey": "PGSSLKEY", "connect_timeout": "PGCONNECT_TIMEOUT", "application_name": "PGAPPNAME"}
    for key, value in parse_qsl(parsed.query, keep_blank_values=True):
        if key not in allowed:
            fail("Unsupported PostgreSQL URL option; configure a backup-compatible URL before upgrading")
        if key in ("sslrootcert", "sslcert", "sslkey") and value not in ("system",):
            value = str(host_path(value, details))
            if not Path(value).is_file():
                fail("The PostgreSQL TLS certificate or key is not readable on the host")
        env[allowed[key]] = value
    return env


def main():
    if len(sys.argv) != 4 or sys.argv[1] not in ("preflight", "backup"):
        fail("Usage: upgrade_database.py preflight|backup CONTAINER_ID BACKUP_DIRECTORY")
    mode, container, output = sys.argv[1:]
    details = inspect(container)
    env = dict(pair.split("=", 1) for pair in details["Config"]["Env"] if "=" in pair)
    url = env.get("DATABASE_URL", "sqlite://data/teleops.db")
    output_dir = Path(output)
    output_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    if not output_dir.is_dir() or not os.access(output_dir, os.W_OK):
        fail("Backup directory is not writable")
    if url.startswith("sqlite://"):
        sqlite_path = unquote(url[len("sqlite://"):].split("?", 1)[0])
        if not sqlite_path or ":memory:" in sqlite_path:
            fail("An in-memory SQLite database cannot be backed up")
        source = host_path(sqlite_path, details)
        if not source.is_file() or not os.access(source, os.R_OK):
            fail("SQLite database file is missing or not readable")
        ext = ".sqlite"
    elif url.startswith(("postgres://", "postgresql://")):
        if not shutil.which("pg_dump"):
            fail("pg_dump is required on the deployment host for PostgreSQL backups")
        pg = pg_env(url, details)
        check = subprocess.run(["pg_dump", "--version"], capture_output=True)
        if check.returncode:
            fail("pg_dump cannot be executed")
        ext = ".dump"
    else:
        fail("Unsupported DATABASE_URL; no backup was made")
    if mode == "preflight":
        if ext == ".dump":
            # A schema-only dump checks credentials, connectivity, TLS and
            # pg_dump/server version compatibility while the old app is live.
            probe = subprocess.run(["pg_dump", "--schema-only", "--file", os.devnull], env=pg, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            if probe.returncode:
                fail("PostgreSQL backup preflight failed; check pg_dump version, credentials, network and TLS")
        print("Database backup preflight passed")
        return
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    fd, name = tempfile.mkstemp(prefix="teleops-" + stamp + "-", suffix=ext, dir=output_dir)
    os.close(fd)
    os.chmod(name, 0o600)
    try:
        if ext == ".sqlite":
            src = sqlite3.connect(source.resolve().as_uri() + "?mode=ro", uri=True)
            try:
                dst = sqlite3.connect(name)
                try:
                    src.backup(dst)
                    if dst.execute("PRAGMA quick_check").fetchone()[0] != "ok":
                        fail("SQLite backup integrity check failed")
                finally:
                    dst.close()
            finally:
                src.close()
        else:
            with open(name, "wb") as stream:
                result = subprocess.run(["pg_dump", "--format=custom"], env=pg, stdout=stream, stderr=subprocess.PIPE)
            if result.returncode:
                fail("PostgreSQL backup failed; check pg_dump version, credentials, network and TLS")
        print("Database backup created: " + name)
    except BaseException:
        Path(name).unlink(missing_ok=True)
        raise


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print("Upgrade backup error: " + str(error), file=sys.stderr)
        sys.exit(1)
