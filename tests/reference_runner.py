"""Integration checks using the pinned PostgreSQL binaries and unchanged SQL."""
import json
import hashlib
import os
import shutil
import signal
import time
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class ReferenceRunnerTest(unittest.TestCase):
    def delayed_server(self, directory, delay=1):
        wrapper = directory / 'delayed-postgres'
        postgres = ROOT / '.cache/reference/install/bin/postgres'
        wrapper.write_text(f'#!{shutil.which("sh")}\nexec "{postgres}" "$@" -c post_auth_delay={delay}\n')
        wrapper.chmod(0o700)
        return wrapper

    def run_case(self, *args, success=False, env=None):
        result = subprocess.run(
            [str(ROOT / 'target/debug/squeal-regress'), 'run', '--engine',
             'reference', *args], cwd=ROOT, env=env, capture_output=True,
            text=True, timeout=120,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        line = next(line for line in result.stdout.splitlines()
                    if line.startswith('Run artifacts: '))
        directory = Path(line.removeprefix('Run artifacts: '))
        report = json.loads((directory / 'report.json').read_text())
        self.assertEqual(report['success'], success)
        self.assertEqual(len(report['tests']), 235)
        self.assertEqual(report['squeal_upstream_passes'], 0)
        self.assertEqual(report['format_version'], 2)
        # Cleanup must reap the real server, including when startup times out.
        self.assertFalse((directory / 'data/postmaster.pid').exists()
                         and self.server_alive(directory))
        return report, directory

    def server_alive(self, directory):
        pid = int((directory / 'data/postmaster.pid').read_text().splitlines()[0])
        try:
            os.kill(pid, 0)
            return True
        except ProcessLookupError:
            return False

    def test_boolean_with_hostile_connection_environment(self):
        env = dict(os.environ, PGHOST='192.0.2.1', PGPORT='1',
                   PGDATABASE='do_not_connect', PGUSER='wrong',
                   PGSERVICE='absent', PGOPTIONS='invalid')
        report, directory = self.run_case(success=True, env=env)
        self.assertTrue(report['source_verified'])
        self.assertEqual([t['name'] for t in report['tests']
                          if t['status'] == 'passed'], ['boolean'])
        self.assertTrue(report['regression_completed'])
        self.assertEqual(report['raw_output_matches'], 1)
        test = next(t for t in report['tests'] if t['name'] == 'boolean')
        self.assertEqual(test['raw_status'], 'passed')
        self.assertTrue(test['qualified_pass'])
        self.assertEqual(test['unmet_prerequisites'], [])
        self.assertEqual(report['regression_working_directory'], str(directory / 'regress'))

    def test_negative_control(self):
        report, directory = self.run_case('--negative-control')
        self.assertEqual(report['origin'], 'negative_control')
        self.assertIn('SQUEAL NEGATIVE CONTROL',
                      (directory / 'regress/regression.diffs').read_text())
        self.assertEqual(next(t['status'] for t in report['tests']
                              if t['name'] == 'boolean'), 'failed')
        self.assertEqual(report['raw_output_matches'], 0)
        self.assertFalse(any(t['qualified_pass'] for t in report['tests']))

    def test_squeal_boolean_and_negative_control(self):
        self.check_squeal_standalone('boolean')

    def test_comments_standalone_reference_and_squeal(self):
        self.check_standalone('comments')

    def test_md5_standalone_reference_and_squeal(self):
        self.check_standalone('md5')

    def check_standalone(self, profile):
        for negative in [False, True]:
            with self.subTest(engine='reference', negative=negative):
                args = ['--profile', profile] + (['--negative-control'] if negative else [])
                report, directory = self.run_case(*args, success=not negative)
                self.assertEqual(report['selected'], [profile])
                test = next(t for t in report['tests'] if t['name'] == profile)
                self.assertEqual(test['prerequisite_tests'], [])
                self.assertEqual(test['qualified_pass'], not negative)
                self.assertEqual(report['raw_output_matches'], 0 if negative else 1)
                if negative:
                    self.assertIn('SQUEAL NEGATIVE CONTROL', (directory / 'regress/regression.diffs').read_text())
        self.check_squeal_standalone(profile)

    def check_squeal_standalone(self, profile):
        for negative in [False, True]:
            with self.subTest(negative=negative):
                result = subprocess.run(
                    [str(ROOT / 'target/debug/squeal-regress'), 'run', '--engine', 'squeal',
                     '--server', str(ROOT / 'target/debug/squeal'), '--profile', profile]
                    + (['--negative-control'] if negative else []),
                    cwd=ROOT, capture_output=True, text=True, timeout=120,
                )
                self.assertEqual(result.returncode == 0, not negative, result.stdout + result.stderr)
                line = next(line for line in result.stdout.splitlines() if line.startswith('Run artifacts: '))
                directory = Path(line.removeprefix('Run artifacts: '))
                report = json.loads((directory / 'report.json').read_text())
                self.assertEqual(report['selected'], [profile])
                test = next(test for test in report['tests'] if test['name'] == profile)
                self.assertTrue(report['source_verified'])
                self.assertTrue(report['regression_completed'])
                self.assertEqual(report['raw_output_matches'], 0 if negative else 1)
                self.assertEqual(report['squeal_upstream_passes'], 0 if negative else 1)
                self.assertEqual(test['qualified_pass'], not negative)
                self.assertEqual(test['unmet_prerequisites'], [])
                if negative:
                    self.assertIn('SQUEAL NEGATIVE CONTROL', (directory / 'regress/regression.diffs').read_text())
                else:
                    expected = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/expected' / f'{profile}.out'
                    actual = directory / 'regress/results' / f'{profile}.out'
                    self.assertEqual(hashlib.sha256(actual.read_bytes()).digest(), hashlib.sha256(expected.read_bytes()).digest())

    def test_missing_server(self):
        report, _ = self.run_case('--server', '/nonexistent/squeal-test-server')
        self.assertIn('spawn', report['error'])
        self.assertFalse(report['regression_completed'])
        test = next(t for t in report['tests'] if t['name'] == 'boolean')
        self.assertEqual(test['raw_status'], 'not_run')
        self.assertEqual(test['status'], 'blocked')
        self.assertTrue(test['score_exclusion_reason'].startswith('not_observed:'))

    def test_startup_exit(self):
        report, _ = self.run_case('--server', shutil.which('false'))
        self.assertIn('server exited during startup', report['error'])

    def test_startup_timeout(self):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = Path(tmp) / 'sleep-server'
            wrapper.write_text(f'#!{shutil.which("sh")}\nexec sleep 30\n')
            wrapper.chmod(0o700)
            report, _ = self.run_case('--server', str(wrapper), '--timeout-secs', '2')
            self.assertIn('server startup timeout', report['error'])

    def test_wrong_reference_version(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'manifest.json').write_text(json.dumps({
                'version': '0', 'source_sha256': 'wrong', 'source': '.', 'files': {},
            }))
            report, _ = self.run_case('--reference-build', tmp)
            self.assertIn('version/source mismatch', report['error'])
            self.assertFalse(report['source_verified'])

    def test_modified_fixture_with_regenerated_manifest(self):
        original = ROOT / '.cache/reference'
        manifest = json.loads((original / 'manifest.json').read_text())
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            for name in ['install', 'build']:
                (base / name).symlink_to(original / name, target_is_directory=True)
            subtree = Path(manifest['source']) / 'src/test/regress'
            shutil.copytree(original / subtree, base / subtree)
            fixture = subtree / 'expected/boolean.out'
            with (base / fixture).open('a') as output:
                output.write('\nunauthorized expected output\n')
            manifest['files'][str(fixture)] = hashlib.sha256(
                (base / fixture).read_bytes()).hexdigest()
            (base / 'manifest.json').write_text(json.dumps(manifest))
            report, _ = self.run_case('--reference-build', str(base))
            self.assertIn('fixture differs from pinned archive', report['error'])
            self.assertFalse(report['source_verified'])

    def test_connection_timeout(self):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = self.delayed_server(Path(tmp), delay=3)
            report, _ = self.run_case('--server', str(wrapper), '--timeout-secs', '1')
            self.assertIn('timed out', report['error'])

    def test_refused_connection(self):
        # Open only for the runner's TCP probe, then refuse the real psql connection.
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = Path(tmp) / 'refuse-server'
            wrapper.write_text(f'''#!{sys.executable}
import socket, sys, time
port = int(sys.argv[sys.argv.index('-p') + 1])
listener = socket.socket()
listener.bind(('127.0.0.1', port))
listener.listen(1)
connection, _ = listener.accept()
listener.close()
connection.close()
time.sleep(30)
''')
            wrapper.chmod(0o700)
            report, directory = self.run_case('--server', str(wrapper))
            self.assertIn('command failed', report['error'])
            self.assertIn('Connection refused', (directory / 'ready.log').read_text())

    def test_regression_timeout(self):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = self.delayed_server(Path(tmp))
            report, _ = self.run_case('--server', str(wrapper), '--timeout-secs', '2')
            invocation = report['invocations'][-1]
            self.assertTrue(invocation['program'].endswith('/pg_regress'))
            self.assertIn('timed out', invocation['error'])
            self.assertFalse(report['regression_completed'])
            self.assertFalse(any(t['qualified_pass'] for t in report['tests']))

    def interrupted_run(self, crash_server):
        with tempfile.TemporaryDirectory() as tmp:
            wrapper = self.delayed_server(Path(tmp))
            process = subprocess.Popen(
                [str(ROOT / 'target/debug/squeal-regress'), 'run', '--engine',
                 'reference', '--server', str(wrapper)], cwd=ROOT,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            directory = None
            try:
                line = process.stdout.readline()
                self.assertTrue(line.startswith('Run artifacts: '), line)
                directory = Path(line.strip().removeprefix('Run artifacts: '))
                marker = 'pg_regress.log' if crash_server else 'ready.log'
                deadline = time.monotonic() + 120
                while not (directory / marker).exists():
                    self.assertIsNone(process.poll(), 'runner exited before fault injection')
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.01)
                if crash_server:
                    pid = int((directory / 'data/postmaster.pid').read_text().splitlines()[0])
                    os.kill(pid, signal.SIGKILL)
                else:
                    process.send_signal(signal.SIGTERM)
                stdout, stderr = process.communicate(timeout=15)
                self.assertNotEqual(process.returncode, 0, stdout + stderr)
                report = json.loads((directory / 'report.json').read_text())
                self.assertFalse(report['success'])
                self.assertEqual(report['squeal_upstream_passes'], 0)
                self.assertIn('server crashed' if crash_server else 'interrupted', report['error'])
                self.assertFalse(self.server_alive(directory))
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.communicate(timeout=120)
                process.stdout.close()
                process.stderr.close()

    def test_mid_run_server_crash(self):
        self.interrupted_run(crash_server=True)

    def test_sigterm_cleanup(self):
        self.interrupted_run(crash_server=False)


if __name__ == '__main__':
    unittest.main(verbosity=2)
