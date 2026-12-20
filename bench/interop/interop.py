#!/usr/bin/env python3
"""Run the PR01 launch and synchronous sample-write comparison on Linux."""

import argparse
import concurrent.futures
import contextlib
import hashlib
import json
import os
import platform
import secrets
import socket
import subprocess
import tempfile
import threading
import time
from pathlib import Path

from fixture import Fixture, RESOURCE, SENDER, client, timed_request

ROOT = Path(__file__).resolve().parents[2]


def run_command(*args, sql=None):
    return subprocess.run(args, input=sql, text=True, check=True, capture_output=True).stdout


class Database:
    def __init__(self, container, connection):
        self.container = container
        self.name = "interop_" + secrets.token_hex(5)
        self.url = connection.rstrip("/") + "/" + self.name

    def query(self, sql, database=None):
        return run_command(
            "docker", "exec", "-i", self.container, "psql", "-XqAt", "-v", "ON_ERROR_STOP=1",
            "-U", "postgres", "-d", database or self.name, sql=sql,
        ).strip()

    def setup(self):
        self.query(f"CREATE DATABASE {self.name};", "postgres")
        for migration in sorted((ROOT / "db/migrations").glob("*.sql")):
            self.query(migration.read_text())
        self.query("""
            CREATE TABLE interop_samples (
                id text PRIMARY KEY,
                payload bytea NOT NULL CHECK (octet_length(payload) = 10240)
            );
        """)
        settings = self.query("""
            SELECT name || '=' || setting FROM pg_settings
            WHERE name IN ('server_version','fsync','synchronous_commit','full_page_writes',
                           'wal_sync_method','track_wal_io_timing','track_io_timing','max_connections')
            ORDER BY name;
        """).splitlines()
        if not {"fsync=on", "synchronous_commit=on", "full_page_writes=on"} <= set(settings):
            raise RuntimeError("PostgreSQL durability settings do not match the benchmark")
        return settings

    def reset(self):
        self.query(f"""
            TRUNCATE interop_samples, lti_launch_challenges;
            DELETE FROM lti_sessions WHERE subject <> '{SENDER}';
            CHECKPOINT;
        """)

    def verify(self, expected_subjects, lineitem):
        actual = self.query(f"""
            SELECT subject FROM lti_sessions
            WHERE subject <> '{SENDER}' AND resource_link_id = '{RESOURCE}'
              AND ags_lineitem = '{lineitem}' ORDER BY 1;
        """).splitlines()
        total, challenges = map(int, self.query("""
            SELECT (SELECT count(*) FROM lti_sessions),
                   (SELECT count(*) FROM lti_launch_challenges);
        """).split("|"))
        return (sorted(expected_subjects) == actual
                and total == len(expected_subjects) + 1 and challenges == 0)

    def verify_samples(self, expected):
        actual = self.query("""
            SELECT id, encode(sha256(payload), 'hex') FROM interop_samples ORDER BY id;
        """).splitlines()
        return dict(row.split("|") for row in actual) == expected

    def counters(self):
        return json.loads(self.query("""
            SELECT json_build_object(
                'wal_bytes', w.wal_bytes, 'wal_sync', w.wal_sync, 'wal_sync_time', w.wal_sync_time,
                'wal_write_time', w.wal_write_time, 'sql_commits', d.xact_commit,
                'sql_rollbacks', d.xact_rollback, 'block_read_time', d.blk_read_time,
                'block_write_time', d.blk_write_time
            ) FROM pg_stat_wal w CROSS JOIN pg_stat_database d
            WHERE d.datname = current_database();
        """))

    def close(self):
        self.query(f"DROP DATABASE IF EXISTS {self.name};", "postgres")


def local_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def await_server(process, port):
    until = time.monotonic() + 10
    while process.poll() is None and time.monotonic() < until:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.1):
                return
        except OSError:
            time.sleep(0.025)
    raise RuntimeError("benchmark server failed to start")


@contextlib.contextmanager
def child(args, env):
    proc = subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
        proc.communicate()


def pss(pid):
    try:
        with open(f"/proc/{pid}/smaps_rollup", encoding="ascii") as smaps:
            for row in smaps:
                if row.startswith("Pss:"):
                    return int(row.split()[1])
    except (FileNotFoundError, ProcessLookupError):
        pass
    return None


class Memory:
    def __init__(self, processes):
        self.processes = processes
        self.phase = "startup"
        self.rows = []
        self.stop = threading.Event()
        self.started = time.monotonic_ns()
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self.sample)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_error):
        self.stop.set()
        self.thread.join()

    def capture(self):
        with self.lock:
            phase = self.phase
            sizes = {name: pss(process.pid) for name, process in self.processes.items()}
            self.rows.append({"offset_ns": time.monotonic_ns() - self.started,
                              "phase": phase, **sizes})

    def sample(self):
        while not self.stop.is_set():
            self.capture()
            self.stop.wait(0.005)


def burst(pool, clients, operation, memory):
    barrier = threading.Barrier(len(clients) + 1, action=memory.capture, timeout=10)

    def one(item):
        barrier.wait()
        started = time.monotonic_ns()
        try:
            return {"started": started, "ns": operation(item)}
        except TimeoutError:
            return {"started": started, "error": "TimeoutError"}
        except Exception as error:
            detail = str(error) if isinstance(error, ValueError) else type(error).__name__
            return {"started": started, "error": detail}

    futures = [pool.submit(one, item) for item in clients]
    zero = time.monotonic_ns()
    barrier.wait()
    results = [future.result() for future in futures]
    memory.capture()
    return [{**row, "started": row["started"] - zero} for row in results]


def workload(fixture, memory, web_port, sample_port, subjects, write_path):
    def perform(item, operation):
        with contextlib.closing(client(item[0])) as connection:
            return operation(connection)

    with concurrent.futures.ThreadPoolExecutor(max_workers=len(subjects)) as pool:
        memory.phase = "login"
        tokens = {}

        def login(item):
            result = perform(item, lambda conn: fixture.login(conn, item[1]))
            tokens[item[1]] = result
            return result[-1]

        login_rows = burst(pool, [(web_port, subject) for subject in subjects], login, memory)
        memory.phase = "callback"

        def launch(item):
            return perform(item, lambda conn: fixture.launch(conn, tokens[item[1]]))

        callback_rows = burst(pool, [(web_port, subject) for subject in subjects], launch, memory)
        payloads = {subject: hashlib.shake_256(subject.encode()).digest(10240)
                    for subject in subjects}
        memory.phase = "sample_write"

        def write(item):
            response, data, latency = perform(item, lambda conn: timed_request(
                conn, "POST", f"/{write_path}/{item[1]}", payloads[item[1]],
                {"Content-Type": "application/octet-stream"},
            ))
            if response.status != 204 or data:
                raise ValueError(f"sample write HTTP {response.status}")
            return latency

        write_rows = burst(pool, [(sample_port, subject) for subject in subjects], write, memory)
        memory.phase = "drain"

    digest = {subject: hashlib.sha256(value).hexdigest() for subject, value in payloads.items()}
    return {"login": login_rows, "callback": callback_rows, "sample_write": write_rows}, digest


def round_trip(args, fixture, db, cohort, pair, condition, server, web_port, sidecar, sample_port, env):
    db.reset()
    aggregates = db.counters()
    driver_cpu_start = time.process_time_ns()
    workload_start = time.monotonic_ns()
    fixture.scores.clear()
    fixture.errors.clear()
    fixture.issued.clear()
    fixture.first_score_received.clear()
    fixture.release_first_score.clear()
    subjects = [f"r{pair}-{cohort}-{i:03}" for i in range(cohort)]
    subprocess_args = [
        args.sender, fixture.reg, fixture.pem, "tool", SENDER, RESOURCE, "--read-results",
    ]
    with child(subprocess_args, env) as sender:
        remapped = {"web_kib": server, "sender_kib": sender}
        if sidecar != server:
            remapped["sample_sidecar_kib"] = sidecar
        write_path = "plain" if condition == "plain" else "sample"
        with Memory(remapped) as memory:
            try:
                if not fixture.first_score_received.wait(timeout=5):
                    raise RuntimeError(f"sender did not reach score endpoint (exit={sender.poll()})")
                rows, digests = workload(fixture, memory, web_port, sample_port, subjects, write_path)
            finally:
                fixture.release_first_score.set()
            stdout, stderr = sender.communicate(timeout=12)
    driver_cpu_ns = time.process_time_ns() - driver_cpu_start
    wall_ns = time.monotonic_ns() - workload_start
    scores = list(fixture.scores)
    pss_overlap = all(any(row["phase"] == leg and all(row[name] is not None for name in remapped)
                          for row in memory.rows) for leg in ("login", "callback", "sample_write"))
    sender_ok = (sender.returncode == 0 and scores == [40, 95] and not fixture.errors
                 and b"reported 95%" in stdout)
    after = db.counters()
    return {
        "condition": condition, "cohort": cohort, "pair": pair, **rows, "pss": memory.rows,
        "sender_ok": sender_ok, "sender_exit": sender.returncode, "scores": scores,
        "pss_overlap": pss_overlap, "wall_ns": wall_ns, "driver_cpu_ns": driver_cpu_ns,
        "sender_error": stderr.decode(errors="replace").splitlines()[0] if stderr else None,
        "sessions_verified": db.verify([] if condition == "plain" else subjects, fixture.lineitem),
        "samples_verified": db.verify_samples({} if condition == "plain" else digests),
        "postgres_delta": {key: after[key] - value for key, value in aggregates.items()},
    }


def measure(args, fixture, db, output):
    env = {**os.environ, "DATABASE_URL": db.url, "SSL_CERT_FILE": str(fixture.root)}
    sample_port, web_port = local_port(), local_port()
    with (child([args.fixture, str(sample_port)], env) as sidecar,
          child([args.web, fixture.reg, str(web_port)], env) as web):
        await_server(sidecar, sample_port)
        await_server(web, web_port)
        with contextlib.closing(client(web_port)) as connection:
            fixture.launch(connection, fixture.login(connection, SENDER))
        for cohort in args.cohorts:
            for pair in range(1, args.pairs + 1):
                # Main's very first round establishes whether the new path can be measured.
                conditions = [(args.variant, web, web_port), ("plain", sidecar, sample_port)]
                for condition, server, port in conditions:
                    row = round_trip(
                        args, fixture, db, cohort, pair, condition, server, port,
                        sidecar, sample_port, env,
                    )
                    output.write(json.dumps(row) + "\n")
                    output.flush()
                    failed = sum("error" in request for leg in ("login", "callback", "sample_write")
                                 for request in row[leg])
                    print(f"{condition} {cohort} pair {pair}: {failed} HTTP errors, "
                          f"storage={row['sessions_verified'] and row['samples_verified']}, "
                          f"sender={row['sender_ok']}", flush=True)
                    if failed or not all(row[key] for key in
                                         ("sessions_verified", "samples_verified", "sender_ok", "pss_overlap")):
                        raise RuntimeError("invalid round; inspect the recorded evidence")


def content_hash(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--web", type=Path, required=True)
    parser.add_argument("--sender", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--pg-container", required=True)
    parser.add_argument("--pg-root-env", default="INTEROP_PG_ROOT", help="environment variable holding a PostgreSQL URL without a database name")
    parser.add_argument("--variant", required=True, choices=("main", "candidate"))
    parser.add_argument("--revision", required=True)
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument("--cohorts", type=int, nargs="+", default=[50, 100, 150])
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.pairs or not all(1 <= count <= 150 for count in args.cohorts):
        parser.error("at least one pair, with cohorts of 1–150 clients, is required")

    db = Database(args.pg_container, os.environ[args.pg_root_env])
    with tempfile.TemporaryDirectory(prefix="repldelta-interop-") as folder, args.out.open("x") as out:
        try:
            settings = db.setup()
            metadata = {
                "revision": args.revision, "variant": args.variant, "pairs": args.pairs,
                "cohorts": args.cohorts, "kernel": platform.release(),
                "cpu_count": len(os.sched_getaffinity(0)),
                "start_load": os.getloadavg(), "postgres": settings,
                "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "binary_sha256": {key: content_hash(getattr(args, key))
                                  for key in ("web", "fixture", "sender")},
            }
            out.write(json.dumps(metadata) + "\n")
            out.flush()
            fixture = Fixture(Path(folder))
            try:
                measure(args, fixture, db, out)
            finally:
                fixture.close()
        finally:
            db.close()


if __name__ == "__main__":
    main()
