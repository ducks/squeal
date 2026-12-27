#!/usr/bin/env python3
"""Summarize added ERROR lines from a completed, unchanged pg_regress run."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re


def category(message):
    message = re.sub(r" at character [0-9]+$", "", message)
    # Group variable identifiers while retaining the original diagnostic per file.
    for prefix in ('unsupported function signature:', 'unsupported table function:'):
        if message.startswith(prefix):
            return prefix[:-1]
    return re.sub(r'"[^"]*"', '"..."', message)


def summarize(report, lines):
    if not report['regression_completed'] or report['engine'] != 'squeal':
        raise ValueError('requires a completed Squeal run')
    tests = report['tests']
    failed = {test['name'] for test in tests if test['raw_status'] == 'failed'}
    counts = {}
    first = {}
    affected = Counter()
    current = None
    seen = set()
    for line in lines:
        if line.startswith('diff -'):
            current = None
        elif current is None and line.startswith('+++ '):
            current = Path(line[4:].split('\t')[0].rstrip()).stem
            if current in counts or current not in failed:
                raise ValueError(f'unexpected or duplicate diff for {current}')
            counts[current] = 0
            seen.clear()
        elif current is not None and line.startswith('+ERROR:  '):
            message = line[9:].rstrip()
            counts[current] += 1
            first.setdefault(current, message)
            key = category(message)
            if key not in seen:
                affected[key] += 1
                seen.add(key)
    if set(counts) != failed:
        raise ValueError(f'missing diffs for {sorted(failed - set(counts))}')
    return {
        'revision': report['engine_revision'],
        'profile': report['profile'],
        'failed_files': len(failed),
        'unqualified_matches': [t['name'] for t in tests
                                if t['raw_status'] == 'passed' and not t['qualified_pass']],
        'no_added_error': sorted(failed - set(first)),
        'first_error_counts': dict(Counter(map(category, first.values())).most_common()),
        'affected_files': dict(affected.most_common()),
        'files': {name: {'first_error': first.get(name), 'added_error_lines': counts[name]}
                  for name in sorted(failed)},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('run', type=Path, help='directory containing report.json and regress/')
    args = parser.parse_args()
    report = json.loads((args.run / 'report.json').read_text())
    with (args.run / 'regress/regression.diffs').open(encoding='utf8', errors='replace') as lines:
        result = summarize(report, lines)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
