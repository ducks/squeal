"""Observe unmodified ActiveRecord against isolated reference and Squeal processes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / '.cache/reference/install/bin'


def run(operations=False):
    script = 'activerecord_operations.rb' if operations else 'activerecord_probe.rb'
    artifacts = ROOT / 'evidence/runs' / f'{time.time_ns()}-{os.getpid()}-activerecord'
    artifacts.mkdir(parents=True)
    report = {'kind': 'activerecord_operations' if operations else 'activerecord_next_gate',
              'engines': {}, 'upstream_pass_credit': 0,
              'revision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
              'revision_dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True).strip()),
              'squeal_sha256': hashlib.sha256((ROOT / 'target/debug/squeal').read_bytes()).hexdigest()}
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    with tempfile.TemporaryDirectory(prefix='squeal-activerecord-') as tmp:
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC', PGCONNECT_TIMEOUT='1')
        data = Path(tmp) / 'reference'
        subprocess.run([str(BIN / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
        for engine in ('reference', 'squeal'):
            with socket.socket() as listener:
                listener.bind(('127.0.0.1', 0))
                port = listener.getsockname()[1]
            command = ([str(BIN / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='] if engine == 'reference' else [str(ROOT / 'target/debug/squeal'), '--listen', f'127.0.0.1:{port}'])
            with (artifacts / f'{engine}.log').open('w') as log:
                process = subprocess.Popen(command, env=env, stdout=log, stderr=log)
                try:
                    deadline = time.monotonic() + 10
                    while True:
                        ready = subprocess.run([str(BIN / 'psql'), '-XAt', '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres', '-c', 'SELECT 1'], env=env, capture_output=True, text=True, timeout=3)
                        if ready.returncode == 0 and ready.stdout.strip() == '1':
                            break
                        if process.poll() is not None or time.monotonic() > deadline:
                            raise RuntimeError(f'{engine} startup failed')
                        time.sleep(.05)
                    result = subprocess.run(['ruby', str(ROOT / 'tests' / script), str(port)], env=env, capture_output=True, text=True, timeout=30)
                    (artifacts / f'{engine}-probe.json').write_text(result.stdout)
                    (artifacts / f'{engine}-probe.stderr').write_text(result.stderr)
                    result.check_returncode()
                    measured = json.loads(result.stdout)
                    if engine == 'reference' and measured['status'] == 'passed':
                        assert measured['server_version'] == 180007, measured
                    report['engines'][engine] = measured
                finally:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(timeout=5)
    report['qualified'] = all(engine['status'] == 'passed' for engine in report['engines'].values())
    if operations:
        reference = report['engines']['reference'].get('outcomes')
        squeal = report['engines']['squeal'].get('outcomes')
        report['outcomes_match'] = bool(reference) and reference == squeal
        report['qualified'] = report['qualified'] and report['outcomes_match']
    (artifacts / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    report['artifacts'] = str(artifacts)
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--operations', action='store_true')
    args = parser.parse_args()
    report = run(args.operations)
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report['qualified'] else 1)
