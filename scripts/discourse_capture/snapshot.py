#!/usr/bin/env python3
"""Audit default text COPY blocks in a trusted plain pg_dump, without executing SQL."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re


IDENT = r'(?:[a-z_][a-z_0-9$]*|"(?:[^"]|"")+")'
COPY = re.compile(rf'COPY ({IDENT})\.({IDENT}) \((({IDENT})(?:, {IDENT})*)\) FROM stdin;\n')
OBJECT = re.compile(r'-- (?:Data for )?Name: (.*); Type: ([A-Z ]+); Schema: (.*); Owner: (.*)\n')


def identifier(value):
    return value[1:-1].replace('""', '"') if value.startswith('"') else value


def inventory(path):
    """Only pg_dump's default one-line headers and LF text rows are supported.

    This is a structural inventory, not a general SQL parser or type validator.
    Copy data is never interpreted as SQL or pg_dump object annotations.
    """
    tables, objects = {}, Counter()
    dump_digest = hashlib.sha256()
    active = None
    with Path(path).open('rb') as stream:
        for number, raw in enumerate(stream, 1):
            dump_digest.update(raw)
            line = raw.decode('utf-8')
            if active is not None:
                if line == '\\.\n':
                    active['data_sha256'] = digest.hexdigest()
                    active = None
                    continue
                if not line.endswith('\n') or '\r' in line or '\0' in line:
                    raise ValueError(f'line {number}: unsupported or truncated COPY row')
                if len(line[:-1].split('\t')) != len(active['columns']):
                    raise ValueError(f'line {number}: COPY field count mismatch')
                active['rows'] += 1
                active['data_bytes'] += len(raw)
                digest.update(raw)
                continue
            match = OBJECT.fullmatch(line)
            if match:
                objects[match[2]] += 1
            if not line.startswith('COPY '):
                continue
            match = COPY.fullmatch(line)
            if not match:
                raise ValueError(f'line {number}: unsupported COPY header')
            schema, table = identifier(match[1]), identifier(match[2])
            key = (schema, table)
            if key in tables:
                raise ValueError(f'line {number}: duplicate COPY relation {key!r}')
            columns = [identifier(m[0]) for m in re.finditer(IDENT, match[3])]
            if len(columns) != len(set(columns)):
                raise ValueError(f'line {number}: duplicate COPY column')
            active = {'schema': schema, 'table': table, 'columns': columns,
                      'rows': 0, 'data_bytes': 0, 'header_line': number}
            tables[key] = active
            digest = hashlib.sha256()
    if active is not None:
        raise ValueError('unterminated COPY block')
    if not tables:
        raise ValueError('no COPY blocks found')
    return {'dump_sha256': dump_digest.hexdigest(), 'objects_from_dump_annotations': dict(sorted(objects.items())),
            'tables': [tables[key] for key in sorted(tables)],
            'table_count': len(tables), 'row_count': sum(t['rows'] for t in tables.values())}


def compare_manifest(report, manifest):
    if manifest.get('synthetic') is not True or manifest.get('postgres_version_num') != 180007:
        raise ValueError('requires a synthetic PostgreSQL 18.7 fixture manifest')
    expected = manifest['table_counts']
    if not expected or any(type(n) is not int or n < 0 for n in expected.values()):
        raise ValueError('invalid fixture table counts')
    actual = {}
    for table in report['tables']:
        if table['schema'] != 'public':
            raise ValueError('fixture manifest has no schema-qualified counts for non-public tables')
        actual[table['table']] = table['rows']
    return {
        'missing_tables': sorted(expected.keys() - actual.keys()),
        'extra_tables': sorted(actual.keys() - expected.keys()),
        'row_count_changes': {name: {'before': expected[name], 'snapshot': actual[name],
                                     'delta': actual[name] - expected[name]}
                              for name in sorted(expected.keys() & actual.keys())
                              if expected[name] != actual[name]},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dump', required=True, type=Path)
    parser.add_argument('--manifest', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    report = inventory(args.dump)
    raw_manifest = args.manifest.read_bytes()
    report['comparison_to_seed'] = compare_manifest(report, json.loads(raw_manifest))
    report['manifest_sha256'] = hashlib.sha256(raw_manifest).hexdigest()
    report['reference_only'] = True
    report['scope'] = 'Structural snapshot inventory; no restore, SQL execution, value decoding or Squeal compatibility claim.'
    report['row_hash_scope'] = 'SHA256 of ordered raw COPY data lines, excluding header and terminator; not order-independent.'
    with args.output.open('x') as output:
        json.dump(report, output, indent=2, sort_keys=True)
        output.write('\n')
    print(f"{report['table_count']} tables, {report['row_count']} rows")
    print(json.dumps(report['comparison_to_seed'], sort_keys=True))
    # Differences are evidence, never silently accepted as an import match.
    return 1 if any(report['comparison_to_seed'].values()) else 0


if __name__ == '__main__':
    raise SystemExit(main())
