"""Translate authenticated relay wake requests into FCM data messages."""

import hashlib
import hmac
import json
import os
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import quote

FCM_SCOPE = "https://www.googleapis.com/auth/firebase.messaging"


def send_wake(session, project, token):
    response = session.post(
        f"https://fcm.googleapis.com/v1/projects/{quote(project, safe='')}/messages:send",
        json={"message": {
            "token": token,
            "data": {"aq": "wake"},
            "android": {"priority": "HIGH", "ttl": "60s", "collapse_key": "aqua-wake"},
        }},
        timeout=5,
    )
    if response.ok:
        return 204
    if response.status_code == 404:
        details = response.json().get("error", {}).get("details", [])
        if any(detail.get("@type") == "type.googleapis.com/google.firebase.fcm.v1.FcmError"
               and detail.get("errorCode") == "UNREGISTERED" for detail in details):
            return 410
    return 502


def make_handler(session, project, relay_keys):
    key_hashes = tuple(hashlib.sha256(key.encode()).digest() for key in relay_keys)

    class Handler(BaseHTTPRequestHandler):
        timeout = 5

        def do_POST(self):
            if self.path != "/v1/wake":
                self.send_error(404)
                return
            scheme, _, key = self.headers.get("Authorization", "").partition(" ")
            supplied = hashlib.sha256(key.encode()).digest()
            if scheme.lower() != "bearer" or not any(
                hmac.compare_digest(supplied, candidate) for candidate in key_hashes
            ):
                self.send_error(401)
                return
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 0 < size <= 8192:
                    raise ValueError()
                data = json.loads(self.rfile.read(size))
                token = data["token"]
                if (data["wake"] is not True or not isinstance(token, str)
                        or not 0 < len(token) <= 4096
                        or not token.isascii() or not token.isprintable()
                        or any(char.isspace() for char in token)):
                    raise ValueError()
            except (KeyError, TypeError, ValueError):
                self.send_error(400)
                return
            try:
                status = send_wake(session, project, token)
            except Exception:
                # The relay must retain its token on provider or credential errors.
                status = 502
            self.send_response(status)
            self.end_headers()

    return Handler


def main():
    import google.auth
    from google.auth.transport.requests import AuthorizedSession

    project = os.environ["AQUA_FCM_PROJECT"]
    relay_keys = os.environ["AQUA_PUSH_GATEWAY_KEYS"].split()
    if not relay_keys:
        raise SystemExit("AQUA_PUSH_GATEWAY_KEYS must contain at least one key")
    credentials, _ = google.auth.default(scopes=[FCM_SCOPE])
    with AuthorizedSession(credentials) as session:
        with HTTPServer(
            ("127.0.0.1", int(os.environ.get("AQUA_PUSH_PORT", "8974"))),
            make_handler(session, project, relay_keys),
        ) as server:
            server.serve_forever()


if __name__ == "__main__":
    main()
