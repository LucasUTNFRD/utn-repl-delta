"""Synthetic Moodle endpoints and signed launch requests for interop.py."""

import base64
import http.client
import json
import secrets
import ssl
import subprocess
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Event, Thread
from urllib.parse import parse_qs, urlencode, urlsplit

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa

ISSUER = "https://moodle.example.test"
CLIENT = "synthetic-tool"
DEPLOYMENT = "synthetic-deployment"
TARGET = "https://tool.example.test/activity"
RESOURCE = "sample-activity"
SENDER = "sender-fixture"
ROLE = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner"
LTI = "https://purl.imsglobal.org/spec/lti/claim/"
AGS = "https://purl.imsglobal.org/spec/lti-ags/"
SCORE = AGS + "scope/score"
RESULT = AGS + "scope/result.readonly"
SCOPES = [SCORE, RESULT]


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def unpack(base64_data):
    return base64.urlsafe_b64decode(base64_data + "=" * (-len(base64_data) % 4))


def token(key, kid, claims):
    segments = ".".join(
        b64(json.dumps(part).encode("utf-8"))
        for part in ({"alg": "RS256", "kid": kid, "typ": "JWT"}, claims)
    ).encode("ascii")
    sig = key.sign(segments, padding.PKCS1v15(), hashes.SHA256())
    return segments.decode("ascii") + "." + b64(sig)


def client(port):
    return http.client.HTTPConnection("127.0.0.1", port, timeout=10)


def timed_request(connection, method, path, body=None, headers=None):
    start = time.monotonic_ns()
    connection.request(method, path, body, headers or {})
    response = connection.getresponse()
    data = response.read()
    return response, data, time.monotonic_ns() - start


class Fixture:
    def __init__(self, folder):
        self.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self.tool_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        self.pem = folder / "tool.pem"
        self.pem.write_bytes(self.tool_key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        ))
        self.root = folder / "root.pem"
        self.scores = []
        self.issued = {}
        self.errors = []
        self.first_score_received = Event()
        self.release_first_score = Event()
        self.httpd = HTTPServer(("127.0.0.1", 0), AgsHandler)
        self.httpd.fixture = self
        self.origin = f"https://127.0.0.1:{self.httpd.server_port}"
        self.lineitem = self.origin + "/lineitem"
        self.reg = folder / "registration.json"
        numbers = self.key.public_key().public_numbers()
        self.reg.write_text(json.dumps({
            "issuer": ISSUER, "client_id": CLIENT, "deployment_id": DEPLOYMENT,
            "authorization_endpoint": ISSUER + "/auth",
            "target_link_uri": TARGET, "redirect_uri": "https://tool.example.test/lti/launch",
            "allowed_roles": [ROLE],
            "jwks": {"keys": [{
                "kty": "RSA", "kid": "platform", "use": "sig", "alg": "RS256",
                "n": b64(numbers.n.to_bytes(256, "big")), "e": "AQAB",
            }]},
            "ags": {"token_endpoint": self.origin + "/token", "service_origin": self.origin},
        }), encoding="utf-8")

        host_key = folder / "tls.pem"
        host_req = folder / "host.csr"
        host_crt = folder / "host.crt"
        ca_key = folder / "root-key.pem"
        extensions = folder / "extensions.cnf"
        extensions.write_text(
            "subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\n"
            "keyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n"
        )
        commands = [
            ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
             "-subj", "/CN=interop-local", "-addext", "basicConstraints=critical,CA:TRUE",
             "-keyout", ca_key, "-out", self.root],
            ["req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=127.0.0.1",
             "-keyout", host_key, "-out", host_req],
            ["x509", "-req", "-days", "1", "-in", host_req, "-CA", self.root,
             "-CAkey", ca_key, "-set_serial", "1", "-extfile", extensions, "-out", host_crt],
        ]
        for command in commands:
            subprocess.run(["openssl", *command], check=True, capture_output=True)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(host_crt, host_key)
        self.httpd.socket = tls.wrap_socket(self.httpd.socket, server_side=True)
        self.thread = Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()
        self.thread.join()

    def login(self, connection, subject):
        query = urlencode({
            "iss": ISSUER, "target_link_uri": TARGET, "client_id": CLIENT,
            "lti_deployment_id": DEPLOYMENT, "login_hint": subject.replace("-", ""),
        })
        response, _, latency = timed_request(connection, "GET", "/lti/login?" + query)
        if response.status != 303:
            raise ValueError(f"login HTTP {response.status}")
        cookie = response.getheader("Set-Cookie").split(";")[0]
        fields = parse_qs(urlsplit(response.getheader("Location")).query)
        now = int(time.time())
        signed = token(self.key, "platform", {
            "iss": ISSUER, "sub": subject, "aud": CLIENT, "iat": now, "exp": now + 120,
            "nonce": fields["nonce"][0], LTI + "deployment_id": DEPLOYMENT,
            LTI + "target_link_uri": TARGET, LTI + "message_type": "LtiResourceLinkRequest",
            LTI + "version": "1.3.0", LTI + "roles": [ROLE],
            LTI + "resource_link": {"id": RESOURCE},
            AGS + "claim/endpoint": {"scope": SCOPES, "lineitem": self.lineitem},
        })
        return fields["state"][0], cookie, signed, latency

    @staticmethod
    def launch(connection, login):
        state, cookie, signed, _ = login
        response, body, latency = timed_request(
            connection, "POST", "/lti/launch", urlencode({"state": state, "id_token": signed}),
            {"Cookie": cookie, "Content-Type": "application/x-www-form-urlencoded"},
        )
        session = any(value.startswith("__Host-lti-session=")
                      for name, value in response.getheaders() if name.lower() == "set-cookie")
        if response.status != 200 or b"LTI launch accepted." not in body or not session:
            raise ValueError(f"unexpected launch response HTTP {response.status}")
        return latency


class AgsHandler(BaseHTTPRequestHandler):
    def dispatch(self):
        fixture = self.server.fixture
        if self.path == "/token" and self.command == "POST":
            form = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
            assertion = form["client_assertion"][0]
            header, claims, sig = assertion.split(".")
            fixture.tool_key.public_key().verify(
                unpack(sig), f"{header}.{claims}".encode(), padding.PKCS1v15(), hashes.SHA256(),
            )
            key = json.loads(unpack(header))
            claim = json.loads(unpack(claims))
            scope, = form["scope"]
            if (key["kid"] != "tool" or key["alg"] != "RS256" or claim["iss"] != CLIENT
                    or claim["sub"] != CLIENT or claim["aud"] != fixture.origin + "/token"
                    or not claim["iat"] <= time.time() < claim["exp"] or scope not in SCOPES
                    or form["grant_type"] != ["client_credentials"]):
                raise ValueError("invalid client assertion or scope")
            bearer = secrets.token_hex(16)
            fixture.issued[bearer] = scope
            return 200, "application/json", {
                "access_token": bearer, "token_type": "Bearer", "expires_in": 60, "scope": scope,
            }

        scope = fixture.issued[self.headers["Authorization"].removeprefix("Bearer ")]
        if self.path == "/lineitem/scores" and self.command == "POST" and scope == SCORE:
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if body["userId"] != SENDER or body["scoreMaximum"] != 100:
                raise ValueError("invalid score target")
            fixture.scores.append(body["scoreGiven"])
            if len(fixture.scores) == 1:
                fixture.first_score_received.set()
                if not fixture.release_first_score.wait(timeout=8):
                    raise TimeoutError("load did not finish during the first score")
            return 204, "application/json", None

        path = urlsplit(self.path)
        if path.path == "/lineitem/results" and self.command == "GET" and scope == RESULT:
            if parse_qs(path.query) != {"user_id": [SENDER]}:
                raise ValueError("invalid result target")
            return 200, "application/vnd.ims.lis.v2.resultcontainer+json", [
                {"userId": SENDER, "resultScore": fixture.scores[-1],
                 "resultMaximum": 100, "scoreOf": fixture.lineitem},
            ]
        raise ValueError("unexpected AGS request")

    def handle_request(self):
        try:
            status, media, response = self.dispatch()
        except Exception as error:
            self.server.fixture.errors.append(type(error).__name__)
            status, media, response = 400, "application/json", {}
        data = json.dumps(response).encode() if response is not None else b""
        self.send_response(status)
        self.send_header("Content-Type", media)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = handle_request

    def log_message(self, *_args):
        pass
