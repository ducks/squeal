import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest


ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('snapshot', ROOT / 'scripts/discourse_capture/snapshot.py')
snapshot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(snapshot)


class SnapshotTest(unittest.TestCase):
    def audit(self, text):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'fixture.sql'
            path.write_text(text)
            return snapshot.inventory(path)

    def test_text_copy_rows_are_not_sql_or_annotations(self):
        report = self.audit(
            '-- Name: example; Type: TABLE; Schema: public; Owner: -\n'
            'COPY public.example (a, b) FROM stdin;\n'
            'COPY public.fake FROM stdin;\t\\N\n'
            '-- Name: fake; Type: TABLE; Schema: public; Owner: -\t\\t\\n\\\\.\n'
            'café\t\n\\.\n'
            'COPY public.empty (id) FROM stdin;\n\\.\n'
        )
        self.assertEqual(report['table_count'], 2)
        self.assertEqual(report['row_count'], 3)
        self.assertEqual(report['objects_from_dump_annotations'], {'TABLE': 1})
        self.assertEqual(report['tables'][0]['rows'], 0)

    def test_quoted_identifiers_and_column_list(self):
        report = self.audit('COPY "public"."a.b" ("with, comma", "a""b") FROM stdin;\nx\ty\n\\.\n')
        self.assertEqual(report['tables'][0]['table'], 'a.b')
        self.assertEqual(report['tables'][0]['columns'], ['with, comma', 'a"b'])

    def test_malformed_or_unsupported_copy_is_rejected(self):
        for text in (
            'SELECT 1;\n',
            'COPY public.t (a) FROM stdin WITH CSV;\n',
            'COPY public.t (a) FROM stdin;\nx\n',
            'COPY public.t (a) FROM stdin;\nx\ty\n\\.\n',
            'COPY public.t (a) FROM stdin;\nx\r\n\\.\n',
            'COPY public.t (a, a) FROM stdin;\n\\.\n',
            'COPY public.t (a) FROM stdin;\n\\.\nCOPY public.t (a) FROM stdin;\n\\.\n',
        ):
            with self.subTest(text=text), self.assertRaises(ValueError):
                self.audit(text)

    def test_manifest_changes_are_explicit_and_preserve_empty_tables(self):
        report = self.audit('COPY public.t (a) FROM stdin;\nx\n\\.\nCOPY public.empty (a) FROM stdin;\n\\.\n')
        manifest = {'synthetic': True, 'postgres_version_num': 180007,
                    'table_counts': {'t': 0, 'missing': 2}}
        self.assertEqual(snapshot.compare_manifest(report, manifest), {
            'missing_tables': ['missing'], 'extra_tables': ['empty'],
            'row_count_changes': {'t': {'before': 0, 'snapshot': 1, 'delta': 1}},
        })
        manifest['table_counts'] = {'t': 1, 'empty': 0}
        self.assertFalse(any(snapshot.compare_manifest(report, manifest).values()))

    def test_hashes_include_data_and_order(self):
        first = self.audit('COPY public.t (a) FROM stdin;\nx\ny\n\\.\n')
        second = self.audit('COPY public.t (a) FROM stdin;\ny\nx\n\\.\n')
        self.assertNotEqual(first['tables'][0]['data_sha256'], second['tables'][0]['data_sha256'])
        self.assertNotEqual(first['dump_sha256'], second['dump_sha256'])

    def test_actual_postgresql_dump(self):
        binary = ROOT / '.cache/reference/install/bin'
        if not (binary / 'pg_dump').exists():
            self.skipTest('build the pinned PostgreSQL reference first')
        with tempfile.TemporaryDirectory(prefix='squeal-snapshot-') as tmp:
            env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
            env.update(PGHOST=tmp, PGPORT='5432', PGUSER='tester', PGDATABASE='postgres',
                       LC_ALL='C', TZ='UTC', PGCONNECT_TIMEOUT='1')
            data = str(Path(tmp) / 'db')
            subprocess.run([str(binary / 'initdb'), '-D', data, '--no-locale', '--encoding=UTF8',
                            '--auth=trust', '--username=tester'], env=env, check=True, capture_output=True)
            with (Path(tmp) / 'server.log').open('w') as log:
                server = subprocess.Popen([str(binary / 'postgres'), '-D', data, '-k', tmp, '-h', ''],
                                          env=env, stdout=log, stderr=log)
                try:
                    deadline = time.monotonic() + 10
                    while subprocess.run([str(binary / 'pg_isready')], env=env, capture_output=True).returncode:
                        if server.poll() is not None or time.monotonic() > deadline:
                            self.fail('reference PostgreSQL failed to start')
                        time.sleep(0.05)
                    sql = '''CREATE TABLE "odd.table" ("a,b" text, "a""b" text);
CREATE TABLE empty (id integer);
INSERT INTO "odd.table" VALUES ('café', NULL), (E'a\\tb', E'line\\nnext'),
  ('COPY public.fake FROM stdin;', '-- Name: fake; Type: TABLE; Schema: public; Owner: -');'''
                    subprocess.run([str(binary / 'psql'), '-X', '-v', 'ON_ERROR_STOP=1', '-c', sql],
                                   env=env, check=True, capture_output=True)
                    dump = Path(tmp) / 'dump.sql'
                    subprocess.run([str(binary / 'pg_dump'), '--no-owner', '--no-acl', '-f', str(dump)],
                                   env=env, check=True, capture_output=True)
                    report = snapshot.inventory(dump)
                    self.assertEqual(report['table_count'], 2)
                    self.assertEqual(report['row_count'], 3)
                    self.assertEqual(report['tables'][1]['columns'], ['a,b', 'a"b'])
                    self.assertEqual(report['objects_from_dump_annotations']['TABLE'], 2)
                finally:
                    server.terminate()
                    server.wait(timeout=10)


if __name__ == '__main__':
    unittest.main()
