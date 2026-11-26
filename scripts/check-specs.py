#!/usr/bin/env python3
"""Validate ARF task records and the pinned PostgreSQL reference."""
import re
import sys
import tomllib
from pathlib import Path


def validate(root):
    root = Path(root)
    upstream = tomllib.loads((root / "upstream.toml").read_text())["postgresql"]
    version = upstream["version"]
    if not re.fullmatch(r"[0-9a-f]{64}", upstream["source_sha256"]):
        raise ValueError("source_sha256 must be a full SHA-256 digest")
    expected_url = f"https://ftp.postgresql.org/pub/source/v{version}/postgresql-{version}.tar.bz2"
    if upstream["source_url"] != expected_url:
        raise ValueError("source URL and version disagree")
    if upstream["source_directory"] != f"postgresql-{version}":
        raise ValueError("source directory and version disagree")
    records = {}
    for path in sorted((root / ".arf/specs").glob("*.arf")):
        record = tomllib.loads(path.read_text())
        for key in ("what", "why", "how", "backup"):
            if not isinstance(record.get(key), str) or not record[key].strip():
                raise ValueError(f"{path.name}: missing {key}")
        context = record["context"]
        if context["id"] != path.stem:
            raise ValueError(f"{path.name}: id does not match filename")
        if context["status"] not in {"planned", "in_progress", "blocked", "complete"}:
            raise ValueError(f"{path.name}: unknown status")
        if context["status"] == "complete" and not context.get("evidence"):
            raise ValueError(f"{path.name}: complete without evidence")
        if context["upstream"] != f"PostgreSQL {version}":
            raise ValueError(f"{path.name}: upstream version mismatch")
        for key in ("acceptance", "validation", "sources"):
            values = context.get(key)
            if not isinstance(values, list) or not values or not all(isinstance(v, str) and v.strip() for v in values):
                raise ValueError(f"{path.name}: missing or invalid {key}")
        if not (root / context["spec"]).is_file():
            raise ValueError(f"{path.name}: missing project spec")
        source_root = root / ".cache" / upstream["source_directory"]
        for reference in context["sources"]:
            relative = Path(reference)
            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError(f"{path.name}: invalid source path {reference}")
            if source_root.exists() and not (source_root / relative).exists():
                raise ValueError(f"{path.name}: missing upstream source {reference}")
        records[path.stem] = context
    if not records:
        raise ValueError("no specs found")
    visiting, visited = set(), set()

    def visit(name):
        if name not in records:
            raise ValueError(f"unknown dependency {name}")
        if name in visiting:
            raise ValueError(f"dependency cycle at {name}")
        if name in visited:
            return
        visiting.add(name)
        for dependency in records[name]["depends_on"]:
            visit(dependency)
        visiting.remove(name)
        visited.add(name)

    for name in records:
        visit(name)
    for path in (root / ".arf/decisions").glob("*.arf"):
        record = tomllib.loads(path.read_text())
        if not all(record.get(key) for key in ("what", "why", "how")):
            raise ValueError(f"{path.name}: incomplete decision")
    return len(records)


if __name__ == "__main__":
    try:
        count = validate(Path(__file__).resolve().parent.parent)
        print(f"Validated {count} ARF specs, dependencies, decisions and upstream pin.")
    except (ValueError, KeyError, OSError, TypeError) as error:
        print(f"Spec validation failed: {error}", file=sys.stderr)
        sys.exit(1)
