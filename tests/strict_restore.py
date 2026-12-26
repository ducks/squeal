"""Replay an unchanged dump, retaining diagnostics even when its time limit expires."""
import argparse
import collections
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

from storage import PSQL, ROOT, Server


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--dump', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/debug/squeal')
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--timeout', type=int, default=180)
    parser.add_argument('--restart-query', help='Compare deterministic query output before and after a process restart')
    args = parser.parse_args()
    if args.timeout <= 0:
        parser.error('--timeout must be positive')
    args.output.mkdir(parents=True, exist_ok=True)
    report = {
        'dump_sha256': hashlib.sha256(args.dump.read_bytes()).hexdigest(),
        'squeal_sha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        'timeout_seconds': args.timeout,
        'timed_out': False,
    }
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        server = Server(base / 'store', base, binary=args.binary.resolve())
        try:
            with (args.output / 'stdout.log').open('w') as stdout, (args.output / 'stderr.log').open('w') as stderr:
                command = [str(PSQL), '-X', '-w', '-At', '-v', 'ON_ERROR_STOP=1',
                           '-v', 'VERBOSITY=verbose', '-h', '127.0.0.1', '-p', str(server.port),
                           '-U', 'tester', '-d', 'postgres', '-f', str(args.dump.resolve())]
                try:
                    completed = subprocess.run(
                        command, stdout=stdout, stderr=stderr, timeout=args.timeout,
                        env={k: v for k, v in os.environ.items() if not k.startswith('PG')},
                    )
                    report['psql_exit'] = completed.returncode
                except subprocess.TimeoutExpired:
                    report['psql_exit'] = None
                    report['timed_out'] = True
            if args.restart_query and report['psql_exit'] == 0:
                before = server.query(args.restart_query)
                server.kill()
                server = Server(base / 'store', base, binary=args.binary.resolve())
                after = server.query(args.restart_query)
                report['restart'] = {
                    'query': args.restart_query,
                    'before_exit': before.returncode,
                    'after_exit': after.returncode,
                    'result_sha256': hashlib.sha256(before.stdout.encode()).hexdigest(),
                    'result_lines': len(before.stdout.splitlines()),
                    'matched': before.returncode == after.returncode == 0 and before.stdout == after.stdout,
                    'stderr': before.stderr + after.stderr,
                }
        finally:
            server.kill()
    report['command_tags'] = dict(collections.Counter(
        line for line in (args.output / 'stdout.log').read_text().splitlines()
        if line in {'SET', 'COMMENT'} or line.startswith(
            ('CREATE ', 'ALTER ', 'DROP ', 'COPY ', 'INSERT ', 'UPDATE ', 'DELETE ')
        )
    ))
    report['stderr'] = (args.output / 'stderr.log').read_text()
    report['full_restore_qualified'] = report['psql_exit'] == 0 and not report['timed_out']
    (args.output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))
    if 'restart' in report and not report['restart']['matched']:
        return 1
    return 124 if report['timed_out'] else report['psql_exit']


if __name__ == '__main__':
    raise SystemExit(main())
