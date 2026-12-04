"""Permintaan HTTP untuk fixture Tahap 1 yang hanya berjalan pada loopback."""
import json
import urllib.error
import urllib.request


def request(route, token=None, payload=None, method=None, headers=None):
    headers = dict(headers or {})
    body = None
    if token:
        headers["Authorization"] = "Bearer " + token
    if payload is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(payload).encode()
    req = urllib.request.Request(
        "http://127.0.0.1:8080" + route, data=body, method=method, headers=headers,
    )
    try:
        with urllib.request.urlopen(req, timeout=10) as result:
            raw = result.read()
            return result.status, json.loads(raw) if raw else None
    except urllib.error.HTTPError as exc:
        return exc.code, None
