"""Measure real ruby-pg against disposable reference and Squeal processes."""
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


def port():
    with socket.socket() as listener:
        listener.bind(('127.0.0.1', 0))
        return listener.getsockname()[1]


def run(diagnostic):
    artifacts = ROOT / 'evidence/runs' / f'{time.time_ns()}-{os.getpid()}-ruby-client'
    artifacts.mkdir(parents=True)
    report = {'kind': 'ruby_pg_client_probe', 'diagnostic': diagnostic, 'qualified': False,
              'upstream_pass_credit': 0, 'engines': {}, 'error': None}
    processes, logs = [], []
    temporary = None
    try:
        report['revision'] = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
        report['dirty'] = bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True))
        report['squeal_sha256'] = hashlib.sha256((ROOT / 'target/debug/squeal').read_bytes()).hexdigest()
        temporary = tempfile.TemporaryDirectory(prefix='squeal-ruby-client-')
        tmp = temporary.name
        env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC', PGCONNECT_TIMEOUT='1')
        version = subprocess.check_output([str(BIN / 'postgres'), '--version'], env=env, text=True, timeout=5).strip()
        if version != 'postgres (PostgreSQL) 18.7':
            raise AssertionError(f'unexpected reference version: {version}')
        report['reference_version'] = version
        report['source_verification'] = 'Version check only; this application probe does not reverify the upstream archive.'
        data = Path(tmp) / 'reference'
        with (artifacts / 'initdb.log').open('w') as log:
            subprocess.run([str(BIN / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8',
                            '--auth=trust', '--username=tester'], env=env, stdout=log, stderr=log,
                           check=True, timeout=30)
        for engine in ('reference', 'squeal'):
            number = port()
            command = ([str(BIN / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(number),
                        '-c', 'unix_socket_directories='] if engine == 'reference' else
                       [str(ROOT / 'target/debug/squeal'), '--listen', f'127.0.0.1:{number}'])
            log = (artifacts / f'{engine}.log').open('w')
            logs.append(log)
            process = subprocess.Popen(command, env=env, stdout=log, stderr=log)
            processes.append(process)
            deadline = time.monotonic() + 10
            while True:
                if process.poll() is not None:
                    raise AssertionError(f'{engine} exited during startup')
                ready = subprocess.run([str(BIN / 'psql'), '-X', '-w', '-At', '-h', '127.0.0.1',
                                        '-p', str(number), '-U', 'tester', '-d', 'postgres', '-c', 'SELECT 1'],
                                       env=env, capture_output=True, text=True, timeout=3)
                if ready.returncode == 0 and ready.stdout == '1\n':
                    break
                if time.monotonic() > deadline:
                    raise TimeoutError(f'{engine} readiness timeout')
                time.sleep(0.05)
            result = subprocess.run(['ruby', str(ROOT / 'tests/ruby_client_probe.rb'), str(number)],
                                    env=env, capture_output=True, text=True, timeout=20)
            (artifacts / f'{engine}-probe.json').write_text(result.stdout)
            (artifacts / f'{engine}-probe.stderr').write_text(result.stderr)
            if result.returncode != 0:
                raise AssertionError(f'{engine} Ruby probe failed with exit {result.returncode}; inspect artifacts')
            measured = json.loads(result.stdout)
            report['engines'][engine] = measured
            if process.poll() is not None:
                raise AssertionError(f'{engine} server exited during Ruby probe')
            if engine == 'reference' and not measured['qualified']:
                raise AssertionError('reference Ruby client baseline did not qualify')
            if engine == 'squeal':
                expected = report['engines']['reference']['probes']
                actual = measured['probes']
                if len(expected) != len(actual):
                    raise AssertionError('missing client probes')
                for baseline, candidate in zip(expected, actual):
                    if candidate == baseline:
                        continue
                    if candidate['name'] == baseline['name'] == 'extended_exec_params' and candidate['status'] == 'unsupported':
                        continue
                    raise AssertionError(f'client probe mismatch: {candidate!r} != {baseline!r}')
                report['qualified'] = measured['qualified']
    except Exception as error:
        report['error'] = f'{type(error).__name__}: {error}'
    finally:
        for process in processes:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
                    report['error'] = report['error'] or 'server cleanup required SIGKILL'
        for log in logs:
            log.close()
        if temporary is not None:
            try:
                temporary.cleanup()
            except OSError as error:
                report['error'] = report['error'] or f'temporary cleanup failed: {error}'
        if report['error']:
            report['qualified'] = False
        report['diagnostic_completed'] = report['error'] is None
        (artifacts / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
        print(f'Client probe report: {artifacts / "report.json"}')
        print(json.dumps({'qualified': report['qualified'], 'diagnostic_completed': report['diagnostic_completed'],
                          'error': report['error']}))
    return 0 if report['error'] is None and (report['qualified'] or diagnostic) else 1


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--diagnostic', action='store_true', help='Allow the explicitly measured extended-query gap; never mark it qualified')
    raise SystemExit(run(parser.parse_args().diagnostic))
