#!/usr/bin/env python3
"""Capture anonymous HTTP evidence from an isolated localhost Discourse boot."""

import argparse
import hashlib
import json
from pathlib import Path
import time
from datetime import datetime, timezone
import urllib.error
import urllib.parse
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def now():
    return datetime.now(timezone.utc).isoformat()


def write_json(path, value):
    with path.open("x", encoding="utf-8") as output:
        json.dump(value, output, indent=2, sort_keys=True)
        output.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--timeout", type=float, default=60)
    args = parser.parse_args()
    base = urllib.parse.urlsplit(args.base_url)
    if (
        base.scheme != "http"
        or base.hostname not in {"localhost", "127.0.0.1", "::1"}
        or base.username is not None
        or base.password is not None
        or base.path not in {"", "/"}
        or base.query
        or base.fragment
    ):
        parser.error("base URL must be an anonymous http:// loopback origin")
    origin = args.base_url.rstrip("/")
    raw_manifest = args.manifest.read_bytes()
    manifest = json.loads(raw_manifest)
    requests = manifest["requests"]
    sentinels = manifest["private_sentinels"]
    if not requests or not sentinels or any(not isinstance(s, str) or not s for s in sentinels):
        parser.error("manifest requires requests and nonempty private sentinel strings")
    for request in requests:
        path = request["path"]
        parsed = urllib.parse.urlsplit(path)
        if not path.startswith("/") or path.startswith("//") or parsed.netloc or parsed.scheme or parsed.fragment:
            parser.error("manifest request paths must be relative to the loopback origin")
        if request["visibility"] not in {"public", "restricted"} or request["format"] not in {"html", "json"}:
            parser.error("manifest request visibility or format is invalid")
    args.output.mkdir(parents=True, exist_ok=False)
    (args.output / "manifest.json").write_bytes(raw_manifest)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    results = []
    for phase in ("cold", "warm"):
        for index, spec in enumerate(requests):
            filename = f"{phase}-{index:03d}.body"
            result = {
                "phase": phase,
                "name": spec["name"],
                "path": spec["path"],
                "format": spec["format"],
                "visibility": spec["visibility"],
                "started_at": now(),
                "errors": [],
            }
            started = time.monotonic()
            try:
                headers = {
                    "Accept": "application/json" if spec["format"] == "json" else "text/html",
                    "User-Agent": "Squeal-Discourse-Reference-Capture/1",
                }
                request = urllib.request.Request(origin + spec["path"], headers=headers)
                try:
                    response = opener.open(request, timeout=args.timeout)
                except urllib.error.HTTPError as error:
                    response = error
                with response:
                    body = response.read(32 * 1024 * 1024 + 1)
                    if len(body) > 32 * 1024 * 1024:
                        raise ValueError("response exceeds 32 MiB capture limit")
                    result["status"] = response.code
                    result["headers"] = {
                        key: response.headers[key]
                        for key in ("Content-Type", "Location", "Cache-Control", "X-Request-Id")
                        if key in response.headers
                    }
                with (args.output / filename).open("xb") as output:
                    output.write(body)
                result.update(body_file=filename, body_bytes=len(body), body_sha256=hashlib.sha256(body).hexdigest())
                text = body.decode("utf-8", errors="replace")
                allowed = [200] if spec["visibility"] == "public" else [403, 404]
                if result["status"] not in allowed:
                    result["errors"].append(f"expected status in {allowed}, got {result['status']}")
                result["private_sentinels_absent"] = all(sentinel not in text for sentinel in sentinels)
                if not result["private_sentinels_absent"]:
                    result["errors"].append("restricted fixture sentinel leaked in response")
                missing = [token for token in spec.get("required_tokens", []) if token not in text]
                result["required_tokens_present"] = not missing
                if missing:
                    result["errors"].append(f"missing required public tokens: {missing}")
                if spec["format"] == "json" and result["status"] == 200:
                    json.loads(body)
            except (OSError, ValueError, urllib.error.URLError) as error:
                result["errors"].append(f"{type(error).__name__}: {error}")
            result["elapsed_seconds"] = round(time.monotonic() - started, 6)
            result["finished_at"] = now()
            result["passed"] = not result["errors"]
            write_json(args.output / f"{phase}-{index:03d}.json", result)
            results.append(result)
            print(f"{phase} {spec['name']}: {result.get('status', 'ERROR')} {'PASS' if result['passed'] else 'FAIL'}", flush=True)
    passed = all(result["passed"] for result in results)
    write_json(args.output / "summary.json", {
        "reference_only": True,
        "base_url": origin,
        "manifest_sha256": hashlib.sha256(raw_manifest).hexdigest(),
        "anonymous": True,
        "cookies_reused": False,
        "redirects_followed": False,
        "cold_scope": "first request pass after externally managed fresh boot; no per-route cache resets",
        "warm_scope": "same ordered requests against the same running server",
        "passed": passed,
        "requests": results,
    })
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
