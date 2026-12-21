#!/usr/bin/env python3
"""Run Moodle interoperability and editor checks against fresh synthetic state."""

from contextlib import ExitStack
import hashlib
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import traceback
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import build_opener, HTTPSHandler, ProxyHandler, Request

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MOODLE_REV = "d204a66488b91202141b60f3e8e190abc294ac49"
MOODLE_SHA = "89ba48bc715ce62058da72ed5753ba4df191c98c14776f8c35118fc99efb09f2"
PHP_IMAGE = "moodlehq/moodle-php-apache@sha256:ef0eb964e9490b1f5d2a0d1afd22182ad46aca2713c7960ca05a87815cef4287"
PG_IMAGE = "postgres@sha256:57c72fd2a128e416c7fcc499958864df5301e940bca0a56f58fddf30ffc07777"
AGS = "https://purl.imsglobal.org/spec/lti-ags/scope/"
KEY_ID = "repldelta-e2e"
MOODLE_HOST = "127.0.0.1"
TOOL_HOST = "127.0.0.2"
HOP_HEADERS = {
    "connection", "keep-alive", "transfer-encoding", "te", "trailer",
    "upgrade", "proxy-authorization", "proxy-authenticate",
}


def run(*args, env=None, cwd=ROOT, input=None, capture=False, quiet=False):
    return subprocess.run(
        args, env=env, cwd=cwd, input=input, text=True, check=True, timeout=900,
        stdout=subprocess.PIPE if capture else subprocess.DEVNULL if quiet else None,
        stderr=subprocess.DEVNULL if quiet else None,
    ).stdout


def free_port():
    with socket.socket() as candidate:
        candidate.bind((MOODLE_HOST, 0))
        return candidate.getsockname()[1]


def retry(test, what):
    for _ in range(120):
        if test():
            return
        time.sleep(0.5)
    raise RuntimeError(f"timed out waiting for {what}")


def openssl(*args, cwd):
    run("openssl", *args, cwd=cwd, quiet=True)


def generate_keys(path):
    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
            "-subj", "/CN=REPL-Delta disposable E2E CA", "-keyout", "ca.key",
            "-out", "ca.pem", "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign",
            "-addext", "subjectKeyIdentifier=hash", cwd=path)
    openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj",
            "/CN=REPL-Delta disposable E2E", "-keyout", "https.key",
            "-out", "https.csr", cwd=path)
    (path / "https.ext").write_text(
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature,keyEncipherment\n"
        "extendedKeyUsage=serverAuth\n"
        "authorityKeyIdentifier=keyid,issuer\n"
        f"subjectAltName=IP:{MOODLE_HOST},IP:{TOOL_HOST}\n"
    )
    openssl("x509", "-req", "-in", "https.csr", "-CA", "ca.pem", "-CAkey",
            "ca.key", "-CAcreateserial", "-days", "2", "-out", "https.pem",
            "-extfile", "https.ext", cwd=path)
    openssl("genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048",
            "-out", "tool.key", cwd=path)
    jwk = run("node", "-e", """
      const { readFileSync } = require('node:fs');
      const { createPublicKey } = require('node:crypto');
      const key = createPublicKey(readFileSync('tool.key')).export({ format: 'jwk' });
      process.stdout.write(JSON.stringify(key));
    """, cwd=path, capture=True)
    return json.dumps({"keys": [dict(json.loads(jwk), alg="RS256", use="sig", kid=KEY_ID)]}).encode()


class Proxy(ThreadingHTTPServer):
    def __init__(self, host, backend, tls, jwks=None):
        super().__init__((host, 0), ProxyRequest)
        self.backend = backend
        self.jwks = jwks
        self.events = []
        self.score_token = None
        self.socket = tls.wrap_socket(self.socket, server_side=True)

    @property
    def origin(self):
        return f"https://{self.server_address[0]}:{self.server_port}"

    def observe(self, method, path, query, body, status, response_body, headers):
        if path == "/lti/launch":
            probe = all(fragment in response_body for fragment in (
                b"<h1>LTI launch accepted.</h1>",
                b"Safe Exam Browser page hashes unavailable.",
                b'href="/workspace"',
            ))
            event = ("launch", method, status, headers.get("Sec-Fetch-Site"), probe)
            self.events.append(event)
        if path == "/jwks.json":
            self.events.append(("keys", status))
        if path == "/mod/lti/token.php":
            (scope,) = parse_qs(body.decode()).get("scope", [""])
            self.events.append(("token", scope, status))
            if status == 200 and scope == AGS + "score":
                self.score_token = json.loads(response_body).get("access_token")
        if method == "POST" and path.endswith("/scores"):
            score = json.loads(body)["scoreGiven"]
            self.events.append(("score", score, status, path, query))
        if method == "GET" and path.endswith("/results"):
            self.events.append(("result", status))


class ProxyRequest(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def forward(self):
        parts = urlsplit(self.path)
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if parts.path == "/jwks.json" and self.server.jwks is not None:
            status = 200
            response_headers = [("Content-Type", "application/json")]
            payload = self.server.jwks
        else:
            backend = http.client.HTTPConnection(MOODLE_HOST, self.server.backend, timeout=35)
            try:
                headers = {key: value for key, value in self.headers.items()
                           if key.lower() not in HOP_HEADERS and not key.lower().startswith("x-forwarded-")}
                headers["X-Forwarded-Proto"] = "https"
                backend.request(self.command, self.path, body if body else None, headers)
                response = backend.getresponse()
                status, response_headers, payload = response.status, response.getheaders(), response.read()
            except (OSError, http.client.HTTPException):
                status, response_headers, payload = 502, [], b""
            finally:
                backend.close()

        self.server.observe(self.command, parts.path, parts.query, body, status, payload, self.headers)
        try:
            self.send_response(status)
            for key, value in response_headers:
                if key.lower() not in HOP_HEADERS | {"content-length"}:
                    self.send_header(key, value)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(payload)
        except (BrokenPipeError, ConnectionResetError, ssl.SSLError):
            # Chromium can cancel subresources when navigating away.
            return

    do_GET = do_POST = do_HEAD = forward


def start_proxy(stack, host, backend, tls, jwks=None):
    proxy = Proxy(host, backend, tls, jwks)
    stack.callback(proxy.server_close)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    stack.callback(proxy.shutdown)
    return proxy


def prepare_moodle(path):
    archive = os.environ.get("REPLDELTA_MOODLE_ARCHIVE")
    if archive:
        archive = Path(archive).resolve()
    else:
        archive = path / "moodle.tar.gz"
        run("curl", "-fsSL",
            f"https://codeload.github.com/moodle/moodle/tar.gz/{MOODLE_REV}", "-o", str(archive))
    with archive.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != MOODLE_SHA:
            raise RuntimeError("Moodle archive checksum mismatch")
    # tarfile's data filter lets the umask determine extracted directory modes.
    private_umask = os.umask(0o022)
    try:
        with tarfile.open(archive) as file:
            file.extractall(path, filter="data")
    finally:
        os.umask(private_umask)
    webroot = path / f"moodle-{MOODLE_REV}"
    shutil.copyfile(HERE / "config.php", webroot / "config.php")
    (webroot / "config.php").chmod(0o644)
    return webroot


def stop_container(name):
    subprocess.run(
        ["docker", "rm", "-fv", name], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        timeout=30, check=False,
    )


def start_db(stack, path, name):
    root_password, moodle_password, tool_password = (secrets.token_hex(24) for _ in range(3))
    envfile = path / "postgres.env"
    envfile.write_text(f"POSTGRES_PASSWORD={root_password}\n")
    host_network = os.environ.get("REPLDELTA_DB_HOST_NETWORK") == "1"
    database_port = str(free_port()) if host_network else "5432"
    if host_network:
        network_args = ["--network", "host", PG_IMAGE,
                        "-c", f"listen_addresses={MOODLE_HOST}", "-p", database_port]
    else:
        network_args = ["-p", f"{MOODLE_HOST}::5432", PG_IMAGE]
    run("docker", "run", "-d", "--name", name, "--env-file", str(envfile), *network_args)
    stack.callback(stop_container, name)
    port = database_port if host_network else (
        run("docker", "port", name, "5432/tcp", capture=True).strip().rsplit(":", 1)[1]
    )

    def ready():
        return subprocess.run(
            ["docker", "exec", name, "pg_isready", "-h", MOODLE_HOST, "-p", database_port, "-U", "postgres"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False,
        ).returncode == 0

    def sql(user, database, statements):
        return run(
            "docker", "exec", "-i", name, "psql", "-p", database_port, "-XAtq", "-v", "ON_ERROR_STOP=1",
            "-U", user, database, input=statements, capture=True,
        ).strip()

    retry(ready, "PostgreSQL")
    sql("postgres", "postgres", f"""
        CREATE ROLE moodle LOGIN PASSWORD '{moodle_password}';
        CREATE ROLE repldelta LOGIN PASSWORD '{tool_password}';
        CREATE DATABASE moodle OWNER moodle;
        CREATE DATABASE repldelta OWNER repldelta;
        REVOKE CONNECT ON DATABASE moodle FROM PUBLIC;
        REVOKE CONNECT ON DATABASE repldelta FROM PUBLIC;
    """)
    for migration in sorted((ROOT / "db/migrations").glob("*.sql")):
        sql("repldelta", "repldelta", migration.read_text())
    return port, moodle_password, f"postgresql://repldelta:{tool_password}@127.0.0.1:{port}/repldelta", sql


def start_moodle(stack, path, name, webroot, backend, moodle_origin, tool_origin, port, db_password, fixture_password):
    loopback = ipaddress.ip_network("127.0.0.0/8").address_exclude(ipaddress.ip_network(TOOL_HOST))
    blocked = [str(network) for network in loopback]
    blocked += ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "0.0.0.0",
                "localhost", "169.254.169.254", "0000::1"]
    envfile = path / "moodle.env"
    envfile.write_text(
        "APACHE_DOCUMENT_ROOT=/var/www/html\n"
        f"MOODLE_ORIGIN={moodle_origin}\nTOOL_ORIGIN={tool_origin}\n"
        f"DATABASE_PORT={port}\nMOODLE_DB_PASSWORD={db_password}\n"
        f"MOODLE_FIXTURE_PASSWORD={fixture_password}\n"
        f"MOODLE_BLOCKED_HOSTS={','.join(blocked)}\n"
    )
    # Only this container sees the additional CA and the loopback Apache listener.
    run("docker", "run", "-d", "--name", name, "--network", "host",
        "--env-file", str(envfile),
        "--mount", f"type=bind,src={webroot},dst=/var/www/html,readonly",
        "--mount", f"type=bind,src={HERE / 'seed.php'},dst=/seed.php,readonly",
        "--mount", f"type=bind,src={path / 'ca.pem'},dst=/usr/local/share/ca-certificates/repldelta.crt,readonly",
        "--tmpfs", "/var/moodledata:uid=33,gid=33,mode=0770",
        "--entrypoint", "/bin/sh", PHP_IMAGE, "-ec",
        f"update-ca-certificates >/dev/null; "
        f"printf 'Listen 127.0.0.1:{backend}\\n' >/etc/apache2/ports.conf; "
        rf"sed -i 's/\*:80>/127.0.0.1:{backend}>/' /etc/apache2/sites-enabled/000-default.conf; "
        "sed -i '/CustomLog/d' /etc/apache2/sites-enabled/000-default.conf; "
        "a2disconf other-vhosts-access-log >/dev/null; "
        "exec apache2-foreground", quiet=True)
    stack.callback(stop_container, name)
    installation = subprocess.run([
        "docker", "exec", "-u", "www-data", name, "sh", "-ec",
        'php /var/www/html/admin/cli/install_database.php --agree-license '
        '--fullname="REPL-Delta disposable test" --shortname="REPLDE2E" '
        '--adminemail=admin@example.invalid --adminpass="$MOODLE_FIXTURE_PASSWORD"',
    ], text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=360, check=False)
    if installation.returncode:
        diagnostics = installation.stdout.replace(db_password, "[redacted]").replace(fixture_password, "[redacted]")
        raise RuntimeError("Moodle database installation failed\n" + diagnostics.strip())
    payload = run("docker", "exec", "-u", "www-data", name, "php", "/seed.php", capture=True)
    return json.loads(payload)


def get(opener, url, headers=None):
    with opener.open(Request(url, headers=headers or {}), timeout=10) as response:
        return json.load(response)


def verify_sends(events, read_result):
    expected = [
        ("token", AGS + "score", 200), ("score", 40),
        ("token", AGS + "score", 200), ("score", 95),
    ]
    if read_result:
        expected += [("token", AGS + "result.readonly", 200), ("result", 200)]
    observed = [event[:2] if event[0] == "score" else event for event in events]
    if observed != expected:
        raise RuntimeError("unexpected Moodle token, score or result sequence")
    scores = [event for event in events if event[0] == "score"]
    if any(not 200 <= event[2] < 300 for event in scores) or scores[0][3:] != scores[1][3:]:
        raise RuntimeError("Moodle did not accept both scores into the same line item")
    print(f"AGS: score 40 HTTP {scores[0][2]}, score 95 HTTP {scores[1][2]}"
          + (", result 95% HTTP 200" if read_result else ""), flush=True)
    return scores[1][3:]


def main():
    os.umask(0o077)
    os.environ.pop("DEBUG", None)
    print(f"Moodle 4.5.8 ({MOODLE_REV}), Playwright 1.58.2", flush=True)
    # Build before starting the services. The SQLx offline metadata lives in the repository.
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    env = {**os.environ, "SQLX_OFFLINE": "true", "CARGO_TARGET_DIR": str(target)}
    run("cargo", "build", "--locked", "-p", "repldelta-web", "--bin", "repldelta-web", env=env)
    run("cargo", "build", "--locked", "-p", "repldelta-web", "--example", "synthetic_ags", env=env)

    report = target / f"moodle-editor-report-{secrets.token_hex(6)}"
    report.mkdir()
    print(f"Moodle editor evidence will be saved in {report}", flush=True)

    with ExitStack() as stack:
        path = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="moodle-e2e-", dir=target)))
        fixture_password = "E2e!" + secrets.token_hex(18)
        unique = path.name
        webroot = prepare_moodle(path)
        jwks = generate_keys(path)
        # The public CA must be readable by Apache's unprivileged PHP process.
        (path / "ca.pem").chmod(0o644)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(path / "https.pem", path / "https.key")
        opener = build_opener(ProxyHandler({}), HTTPSHandler(context=ssl.create_default_context(cafile=path / "ca.pem")))
        moodle_backend = free_port()
        tool_backend = free_port()
        while tool_backend == moodle_backend:
            tool_backend = free_port()
        moodle = start_proxy(stack, MOODLE_HOST, moodle_backend, tls)
        tool = start_proxy(stack, TOOL_HOST, tool_backend, tls, jwks)
        port, db_password, database_url, sql = start_db(stack, path, unique + "-pg")
        print("Installing disposable Moodle and provisioning the course", flush=True)
        fixture = start_moodle(stack, path, unique + "-php", webroot, moodle.backend,
                               moodle.origin, tool.origin, port, db_password, fixture_password)
        browser_home = path / "chromium-home"
        trust = browser_home / ".pki/nssdb"
        trust.mkdir(parents=True)
        run("certutil", "-N", "-d", f"sql:{trust}", "--empty-password")
        run("certutil", "-A", "-d", f"sql:{trust}", "-n", "REPL-Delta disposable CA",
            "-t", "C,,", "-i", str(path / "ca.pem"))
        fixture |= {"browser_home": str(browser_home), "moodle_origin": moodle.origin,
                    "tool_origin": tool.origin, "editor_report": str(report)}
        fixture_file = path / "fixture.json"
        fixture_file.write_text(json.dumps(fixture))
        for filename in ("browser.mjs", "editor-benchmark.mjs", "package.json", "package-lock.json"):
            shutil.copyfile(HERE / filename, path / filename)
        run("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", cwd=path)
        run("npm", "exec", "--no", "--", "playwright", "install", "chromium", cwd=path)
        env |= {
            "DATABASE_URL": database_url,
            "SSL_CERT_FILE": str(path / "ca.pem"),
        }
        platform_jwks = get(opener, moodle.origin + "/mod/lti/certs.php")
        registration = path / "registration.json"
        registration.write_text(json.dumps({
            "issuer": moodle.origin, "client_id": fixture["client_id"],
            "deployment_id": fixture["deployment_id"],
            "authorization_endpoint": moodle.origin + "/mod/lti/auth.php",
            "target_link_uri": tool.origin + "/lti/launch",
            "redirect_uri": tool.origin + "/lti/launch",
            "allowed_roles": [
                "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner",
                "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor",
            ],
            "jwks": platform_jwks,
            "ags": {"service_origin": moodle.origin,
                    "token_endpoint": moodle.origin + "/mod/lti/token.php"},
        }))
        web = subprocess.Popen([target / "debug/repldelta-web", registration, str(tool.backend)], cwd=ROOT, env=env)
        def stop_web():
            if web.poll() is None:
                web.terminate()
                web.wait(timeout=10)
        stack.callback(stop_web)

        def browser(stage):
            browser_env = {key: os.environ[key] for key in ("HOME", "PATH", "PLAYWRIGHT_BROWSERS_PATH")
                           if key in os.environ}
            browser_env["MOODLE_FIXTURE_PASSWORD"] = fixture_password
            run("node", "browser.mjs", str(fixture_file), stage, cwd=path, env=browser_env)

        browser("launch")
        expected = ("launch", "POST", 200, "cross-site", True)
        if tool.events != [expected, expected]:
            raise RuntimeError("expected exactly two successful real cross-site LTI launches")
        print("Learner browser and both learner contexts closed before AGS delivery", flush=True)

        def sender(actor, *args, check=True):
            first_event = len(moodle.events)
            command = [
                target / "debug/examples/synthetic_ags", registration, path / "tool.key",
                KEY_ID, str(fixture["users"][actor]), fixture["resource_link"], *args,
            ]
            result = subprocess.run(command, env=env, cwd=ROOT, text=True, capture_output=True,
                                    timeout=45, check=False)
            if check and result.returncode:
                statuses = [f"{event[0]} HTTP {event[1] if event[0] == 'result' else event[2]}"
                            for event in moodle.events[first_event:]]
                attempts = ", ".join(statuses) or "no Moodle AGS response"
                raise RuntimeError(f"Synthetic sender failed for {actor} ({attempts})")
            return result

        first_event = len(moodle.events)
        sender("reader", "--read-results")
        lineitem = verify_sends(moodle.events[first_event:], True)
        writer_id = int(fixture["users"]["writer"])
        resource = int(fixture["resource_link"])
        condition = f"subject = '{writer_id}' AND resource_link_id = '{resource}'"
        narrowed = sql("repldelta", "repldelta", f"""
            UPDATE lti_sessions SET ags_scopes = ARRAY['{AGS}score']
            WHERE {condition} AND ags_scopes @> ARRAY['{AGS}score', '{AGS}result.readonly']
            RETURNING cardinality(ags_scopes);
        """)
        if narrowed != "1":
            raise RuntimeError("expected precisely one stock Moodle grant with both scopes")
        first_event = len(moodle.events)
        denied = sender("writer", "--read-results", check=False)
        if (denied.returncode == 0
                or "the selected launch does not grant result access" not in denied.stderr
                or moodle.events[first_event:]):
            raise RuntimeError("downscoped grant did not reject result access before sending")
        print("Locally downscoped Moodle grant: result read rejected before network requests", flush=True)
        sender("writer")
        score_path, score_query = verify_sends(moodle.events[first_event:], False)
        if (score_path, score_query) != lineitem or ("keys", 200) not in tool.events or not moodle.score_token:
            raise RuntimeError("Moodle key retrieval, line item or score token verification failed")
        query = parse_qs(score_query)
        query["user_id"] = [str(writer_id)]
        results_path = score_path.removesuffix("/scores") + "/results"
        try:
            get(opener, moodle.origin + results_path + "?" + urlencode(query, doseq=True),
                headers={
                    "Accept": "application/vnd.ims.lis.v2.resultcontainer+json",
                    "Authorization": "Bearer " + moodle.score_token,
                })
        except HTTPError as denied:
            if denied.code not in (401, 403):
                raise RuntimeError(f"unexpected Moodle results status {denied.code}") from None
            print(f"Moodle denied result read with score-only token: HTTP {denied.code}", flush=True)
        else:
            raise RuntimeError("Moodle allowed result access with a score-only token")
        for actor in ("reader", "writer"):
            learner_id = int(fixture["users"][actor])
            history = sql("moodle", "moodle", f"""
                SELECT h.finalgrade::integer
                FROM mdl_grade_grades_history h
                JOIN mdl_grade_items i ON i.id = h.itemid
                WHERE h.userid = {learner_id} AND i.itemtype = 'mod'
                    AND i.itemmodule = 'lti' AND i.iteminstance = {resource}
                    AND h.finalgrade IS NOT NULL
                ORDER BY h.id;
            """)
            if history.splitlines() != ["40", "95"]:
                raise RuntimeError("Moodle grade history did not record 40 then 95")
        print("Moodle grade history: 40 then 95 for both learners", flush=True)
        browser("gradebook")
        browser("editor")
        if os.environ.get("REPLDELTA_EDITOR_BENCHMARK") == "1":
            browser("editor-benchmark")


def interrupted(_signum, _frame):
    raise KeyboardInterrupt


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except (RuntimeError, subprocess.SubprocessError, OSError) as failure:
        print(f"Integration check failed ({type(failure).__name__})", file=sys.stderr)
        print("Failed checks at lines " + ", ".join(str(frame.lineno) for frame in traceback.extract_tb(failure.__traceback__) if frame.filename == __file__), file=sys.stderr)
        if isinstance(failure, URLError) and isinstance(failure.reason, ssl.SSLCertVerificationError):
            print("Certificate verification failed: " + failure.reason.verify_message, file=sys.stderr)
        if isinstance(failure, RuntimeError):
            print(failure, file=sys.stderr)
        sys.exit(1)
