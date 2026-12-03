#!/usr/bin/env python3
"""Inventory reference libpq traces and HTTP results without inferring SQL types."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re


HEADER = re.compile(r"^(?:\d{4}-\d\d-\d\d [\d:.]+\t)?([FB])\t(\d+)\t(\w+)(?:\t|$)", re.M)
CATALOG = re.compile(r"\b(?:pg_catalog\s*\.\s*)?pg_[a-z_]+\b|\binformation_schema\s*\.\s*[a-z_]+", re.I)
WRITE = re.compile(r"\b(?:INSERT\s+INTO|UPDATE|DELETE\s+FROM|MERGE\s+INTO|CREATE|ALTER|DROP|TRUNCATE|COPY)\b", re.I)
ROW_FIELD = re.compile(r'\s*"(.*?)"\s+(-?\d+)\s+(\d+)\s+(-?\d+)\s+(\d+)\s+(-?\d+)\s+(\d+)', re.S)


def messages(text):
    headers = list(HEADER.finditer(text))
    if text.strip() and not headers:
        raise ValueError("nonempty trace has no recognized libpq message headers")
    if headers and text[:headers[0].start()].strip():
        raise ValueError("unrecognized text before first trace message")
    line = 1
    previous = 0
    for index, header in enumerate(headers):
        line += text.count("\n", previous, header.start())
        previous = header.start()
        end = headers[index + 1].start() if index + 1 < len(headers) else len(text)
        yield header.group(1), header.group(3), text[header.end():end].strip(), line


def oid_vector(payload):
    numbers = [int(value) for value in payload.split()]
    if not numbers or numbers[0] != len(numbers) - 1:
        raise ValueError("OID vector count mismatch")
    return numbers[1:]


def row_fields(payload):
    count, _, rest = payload.partition(" ")
    fields = []
    while rest.strip():
        match = ROW_FIELD.match(rest)
        if not match:
            raise ValueError("unrecognized RowDescription field")
        name, table, attribute, oid, size, modifier, format_code = match.groups()
        fields.append({"name": name, "table_oid": int(table), "attribute_number": int(attribute),
                       "type_oid": int(oid), "type_size_wire": int(size),
                       "type_modifier": int(modifier), "format": int(format_code)})
        rest = rest[match.end():]
    if len(fields) != int(count):
        raise ValueError("RowDescription count mismatch")
    return fields


def bind_formats(payload):
    match = re.match(r'^"[^"\n]*"\s+"[^"\n]*"\s+(.*)', payload, re.S)
    if not match:
        raise ValueError("unsupported Bind portal/statement name")
    rest = match.group(1)
    count, _, rest = rest.partition(" ")
    count = int(count)
    formats = []
    for _ in range(count):
        value, _, rest = rest.partition(" ")
        formats.append(int(value))
    parameter_count, _, rest = rest.partition(" ")
    parameter_count = int(parameter_count)
    # Values are not escaped by libpq, so do not pretend this is a lossless decoder.
    # The result-format vector follows the final quoted value or NULL length.
    suffix = rest.rsplit("'", 1)[-1].split()
    if "'" not in rest:
        lengths = suffix[:parameter_count]
        if any(value != "-1" for value in lengths) or len(lengths) != parameter_count:
            raise ValueError("cannot locate Bind result formats")
        suffix = suffix[parameter_count:]
    else:
        while suffix and suffix[0] == "-1":
            suffix = suffix[1:]
    result_formats = oid_vector(" ".join(suffix))
    if count not in (0, 1, parameter_count):
        raise ValueError("invalid Bind parameter format count")
    return {"parameter_count": parameter_count, "parameter_format_codes": formats,
            "result_format_codes": result_formats}


def summarize(trace_dir, http_path):
    counts, sql, catalogs, row_signatures, bind_signatures = (Counter() for _ in range(5))
    parse_oids, described_oids, result_oids, command_tags = (Counter() for _ in range(4))
    warnings, files, metadata = [], [], []
    traces = sorted(trace_dir.glob("*.trace"))
    if not traces:
        raise ValueError(f"no .trace files in {trace_dir}")
    for path in traces:
        raw = path.read_bytes()
        files.append({"name": path.name, "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        for direction, kind, payload, line in messages(raw.decode("utf-8", errors="strict")):
            counts[f"{direction}:{kind}"] += 1
            try:
                statement = None
                if direction == "F" and kind == "Query":
                    if not (payload.startswith('"') and payload.endswith('"')):
                        raise ValueError("unrecognized Query payload")
                    statement = payload[1:-1]
                elif direction == "F" and kind == "Parse":
                    match = re.fullmatch(r'"[^"\n]*"\s+"(.*)"\s+(\d+(?:\s+-?\d+)*)', payload, re.S)
                    if not match:
                        raise ValueError("unrecognized Parse payload")
                    statement = match.group(1)
                    parse_oids.update(oid_vector(match.group(2)))
                elif direction == "F" and kind == "Bind":
                    bind_signatures[json.dumps(bind_formats(payload), sort_keys=True)] += 1
                elif direction == "B" and kind == "ParameterDescription":
                    described_oids.update(oid_vector(payload))
                elif direction == "B" and kind == "RowDescription":
                    fields = row_fields(payload)
                    row_signatures[json.dumps(fields, sort_keys=True)] += 1
                    result_oids.update(field["type_oid"] for field in fields)
                elif direction == "B" and kind == "CommandComplete":
                    command_tags[payload.strip('"')] += 1
                if statement is not None:
                    sql[statement] += 1
                    catalogs.update(set(match.group(0).lower() for match in CATALOG.finditer(statement)))
            except (ValueError, IndexError) as error:
                warnings.append({"file": path.name, "line": line, "message": kind, "error": str(error)})
        sidecar = path.with_suffix(".jsonl")
        if sidecar.exists():
            metadata.extend(json.loads(line) for line in sidecar.read_text().splitlines() if line.strip())
    http = json.loads(http_path.read_text()) if http_path else None
    return {
        "reference_only": True,
        "review_status": "requires human review",
        "scope": "libpq message inventory, not SQL execution counts or Squeal compatibility",
        "limitations": [
            "SQL occurrence counts count frontend Query/Parse messages, not Execute messages or individual statements.",
            "Catalog identifiers and write candidates use lexical matching, including strings/comments; review against raw SQL.",
            "Parse OID 0 means unspecified. No server-inferred parameter OID is claimed without ParameterDescription.",
            "No per-request SQL attribution is inferred from timestamps.",
            "libpq trace strings are not escaped losslessly; preserve raw traces and review parser warnings.",
            "Bind format vectors are raw: empty means all text; one code applies to all values.",
        ],
        "files": files, "connection_events": metadata, "message_counts": dict(sorted(counts.items())),
        "sql": [{"sql": statement, "frontend_occurrences": count,
                 "write_candidate": bool(WRITE.search(statement))} for statement, count in sql.most_common()],
        "catalog_identifier_candidates": dict(catalogs.most_common()),
        "parse_parameter_oid_counts": dict(sorted(parse_oids.items())),
        "described_parameter_oid_counts": dict(sorted(described_oids.items())),
        "result_type_oid_counts": dict(sorted(result_oids.items())),
        "command_complete_tags": dict(command_tags.most_common()),
        "bind_format_signatures": [{"count": count, **json.loads(value)} for value, count in bind_signatures.most_common()],
        "row_description_signatures": [{"count": count, "fields": json.loads(value)} for value, count in row_signatures.most_common()],
        "parse_warnings": warnings,
        "http": None if http is None else {
            "passed": http["passed"], "anonymous": http["anonymous"],
            "requests": [{key: request.get(key) for key in (
                "phase", "name", "path", "status", "passed", "private_sentinels_absent", "errors"
            )} for request in http["requests"]],
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trace-dir", type=Path, required=True)
    parser.add_argument("--http-summary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = summarize(args.trace_dir, args.http_summary)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(result, output, indent=2, sort_keys=True)
        output.write("\n")
    print(f"{len(result['files'])} traces, {len(result['sql'])} unique SQL messages, {len(result['parse_warnings'])} parser warnings")
    return 1 if result["parse_warnings"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
