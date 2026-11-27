"""Integration checks using the pinned PostgreSQL binaries and unchanged SQL."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class ReferenceRunnerTest(unittest.TestCase):
    def run_case(self, *args, success=False, env=None):
        result = subprocess.run(
            [str(ROOT / 'target/debug/squeal-regress'), 'run', '--engine',
             'reference', *args], cwd=ROOT, env=env, capture_output=True,
            text=True, timeout=60,
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        line = next(line for line in result.stdout.splitlines()
                    if line.startswith('Run artifacts: '))
        directory = Path(line.removeprefix('Run artifacts: '))
        report = json.loads((directory / 'report.json').read_text())
        self.assertEqual(report['success'], success)
        self.assertEqual(len(report['tests']), 235)
        self.assertEqual(report['squeal_upstream_passes'], 0)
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
        report, _ = self.run_case(success=True, env=env)
        self.assertTrue(report['source_verified'])
        self.assertEqual([t['name'] for t in report['tests']
                          if t['status'] == 'passed'], ['boolean'])

    def test_negative_control(self):
        report, directory = self.run_case('--negative-control')
        self.assertEqual(report['origin'], 'negative_control')
        self.assertIn('SQUEAL NEGATIVE CONTROL',
                      (directory / 'regress/regression.diffs').read_text())
        self.assertEqual(next(t['status'] for t in report['tests']
                              if t['name'] == 'boolean'), 'failed')

    def test_missing_server(self):
        report, _ = self.run_case('--server', '/nonexistent/squeal-test-server')
        self.assertIn('spawn', report['error'])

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


if __name__ == '__main__':
    unittest.main(verbosity=2)
