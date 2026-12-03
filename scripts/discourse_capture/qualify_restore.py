#!/usr/bin/env python3
"""Compare a reference restore dump with its immutable input, without executing SQL."""

import argparse
import hashlib
import json
from pathlib import Path
import re

from snapshot import inventory


RESTRICT = re.compile(rb'^\\(unrestrict|restrict) ([A-Za-z0-9]+)\n', re.M)


def canonical_dump(raw):
    commands = list(RESTRICT.finditer(raw))
    if (len(commands) != 2 or commands[0][1] != b'restrict'
            or commands[1][1] != b'unrestrict' or commands[0][2] != commands[1][2]):
        raise ValueError('expected one matching pg_dump restrict/unrestrict pair')
    return RESTRICT.sub(b'', raw)


def qualify(source, restored):
    original, result = Path(source).read_bytes(), Path(restored).read_bytes()
    left, right = canonical_dump(original), canonical_dump(result)
    return {
        'reference_only': True,
        'passed': left == right,
        'source_sha256': hashlib.sha256(original).hexdigest(),
        'restored_sha256': hashlib.sha256(result).hexdigest(),
        'source_canonical_sha256': hashlib.sha256(left).hexdigest(),
        'restored_canonical_sha256': hashlib.sha256(right).hexdigest(),
        'normalization': 'Remove exactly one matching randomized pg_dump restrict/unrestrict pair per file. No SQL, row, sequence or schema normalization.',
        'source_inventory': inventory(source),
        'restored_inventory': inventory(restored),
        'scope': 'Strict logical pg_dump round trip, not physical storage identity, Squeal import or application replay.',
    }


def check_manifest(report, manifest):
    if manifest.get('server_version') != 180007 or manifest.get('reference_only') is not True:
        raise ValueError('requires a PostgreSQL 18.7 reference manifest')
    expected = {(t['schema'], t['table']): t['rows'] for t in report['source_inventory']['tables']}
    actual = {(t['schema'], t['name']): t['rows'] for t in manifest['tables']}
    if len(actual) != len(manifest['tables']):
        raise ValueError('duplicate relation in restored manifest')
    if any(type(count) is not int or count < 0 for count in actual.values()):
        raise ValueError('invalid restored row count')
    return expected == actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--restored', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--manifest', required=True, type=Path)
    args = parser.parse_args()
    report = qualify(args.source, args.restored)
    raw_manifest = args.manifest.read_bytes()
    report['manifest_sha256'] = hashlib.sha256(raw_manifest).hexdigest()
    report['live_table_counts_match'] = check_manifest(report, json.loads(raw_manifest))
    report['passed'] = report['passed'] and report['live_table_counts_match']
    with args.output.open('x') as output:
        json.dump(report, output, indent=2, sort_keys=True)
        output.write('\n')
    print('reference restore PASS' if report['passed'] else 'reference restore FAIL')
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
