"""Real-process storage recovery and fault tests. No production paths are used."""
import copy
import hashlib
import json
import os
import shutil
import socket
import struct
import subprocess
import tarfile
import tempfile
import time
import unittest
from pathlib import Path
from wire_server import exact, message, packet, until_ready
from extended_wire import bind, execute, parse, row_values

ROOT = Path(__file__).resolve().parent.parent
NORMAL = ROOT / 'target/debug/squeal'
FAULTS = ROOT / 'target/faults/debug/squeal'
PSQL = ROOT / '.cache/reference/install/bin/psql'


class Server:
    def __init__(self, root, log_root, binary=NORMAL, fault=None, checkpoint=16, extra=(), cwd=None, layout=None, defer_fault=False):
        self.root = Path(root)
        self.event = Path(log_root) / f'event-{time.time_ns()}'
        self.arm_path = Path(log_root) / f'arm-{time.time_ns()}'
        self.log_path = Path(log_root) / f'log-{time.time_ns()}'
        self.log = self.log_path.open('w')
        env = {k: v for k, v in os.environ.items() if not k.startswith(('PG', 'SQUEAL_TEST_'))}
        env.update(LC_ALL='C', TZ='UTC')
        if fault:
            env.update(SQUEAL_TEST_FAULT=fault, SQUEAL_TEST_EVENT=str(self.event))
            if defer_fault:
                env['SQUEAL_TEST_ARM'] = str(self.arm_path)
        self.process = subprocess.Popen(
            [str(binary), '--listen', '127.0.0.1:0', '--data-dir', str(root),
             '--checkpoint-every', str(checkpoint), *(['--wal-layout', layout] if layout else []), *extra],
            env=env, cwd=cwd, stdout=subprocess.PIPE, stderr=self.log, text=True,
        )
        line = self.process.stdout.readline().strip()
        if not line.startswith('Squeal listening on '):
            self.process.wait(timeout=5)
            self.process.stdout.close()
            self.log.close()
            raise AssertionError(self.log_path.read_text())
        self.port = int(line.rsplit(':', 1)[1])

    def query(self, sql, database='postgres'):
        env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
        env.update(LC_ALL='C', HOME=str(self.event.parent))
        return subprocess.run(
            [str(PSQL), '-X', '-w', '-At', '-h', '127.0.0.1', '-p', str(self.port),
             '-U', 'tester', '-d', database, '-c', sql],
            capture_output=True, text=True, env=env, timeout=10,
        )

    def client(self):
        sock = socket.create_connection(('127.0.0.1', self.port), timeout=5)
        data = struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0\0'
        sock.sendall(struct.pack('!I', len(data) + 4) + data)
        until_ready(sock)
        return sock

    def pause(self):
        deadline = time.monotonic() + 10
        while not self.event.exists():
            if self.process.poll() is not None:
                raise AssertionError(self.log_path.read_text())
            if time.monotonic() >= deadline:
                raise AssertionError('fault boundary was not reached')
            time.sleep(0.01)

    def arm_fault(self):
        self.arm_path.touch()

    def kill(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=5)
        self.process.stdout.close()
        self.log.close()


class StorageTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='squeal-storage-')
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.seed = self.path / 'seed'
        server = self.start(self.seed)
        self.ok(server, 'CREATE TABLE ledger (n int, label text)')
        self.ok(server, "INSERT INTO ledger VALUES (1, 'seed')")
        server.kill()

    def start(self, path, **kwargs):
        kwargs.setdefault('layout', 'append')
        server = Server(path, self.path, **kwargs)
        self.addCleanup(server.kill)
        return server

    def ok(self, server, sql, database='postgres'):
        result = server.query(sql, database)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def copy(self, name):
        path = self.path / name
        shutil.copytree(self.seed, path)
        return path

    def file(self, root, name):
        return next(root.glob(f'db-*/{name}'))

    def fails_startup(self, root, text):
        result = subprocess.run(
            [str(NORMAL), '--listen', '127.0.0.1:0', '--data-dir', str(root)],
            capture_output=True, text=True, timeout=5,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(text, result.stderr)
        self.assertNotIn('listening', result.stdout)

    def rewrite_catalog_records(self, root, filename, mutate):
        path = self.file(root, filename)
        data = path.read_bytes()
        rewritten = bytearray(data[:40])
        # Preserve legacy catalog/migration coverage by emitting snapshots after
        # independently reconstructing the new delta stream. Delta corruption
        # itself is exercised separately, without converting its records.
        for _, _, sequence, catalog in self.catalog_records(root, filename):
            mutate(catalog)
            rewritten.extend(self.record(b'SQREC001', sequence, catalog))
        path.write_bytes(rewritten)

    def record(self, magic, sequence, value):
        payload = json.dumps(value).encode()
        fields = struct.pack('!QQ', sequence, len(payload))
        return magic + fields + hashlib.sha256(fields + payload).digest() + payload

    def catalog_records(self, root, filename):
        data = self.file(root, filename).read_bytes()
        catalog = {'tables': {}}
        previous = 0
        if filename == 'wal' and list(root.glob('db-*/checkpoint')):
            checkpoint = self.catalog_records(root, 'checkpoint')[-1]
            previous, catalog = checkpoint[2], checkpoint[3]
        records = []
        offset = 40
        while offset < len(data):
            magic = data[offset:offset + 8]
            self.assertIn(magic, [b'SQREC001', b'SQDEL001'])
            sequence = struct.unpack('!Q', data[offset + 8:offset + 16])[0]
            length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
            end = offset + 56 + length
            payload = data[offset + 56:end]
            self.assertEqual(hashlib.sha256(data[offset + 8:offset + 24] + payload).digest(), data[offset + 24:offset + 56])
            decoded = json.loads(payload)
            if sequence > previous:
                if magic == b'SQREC001':
                    catalog = decoded
                else:
                    self.assertEqual(decoded['base_sequence'], previous)
                    next_catalog = decoded['catalog']
                    self.assertEqual(set(next_catalog['tables']), set(decoded['rows']))
                    for name, change in decoded['rows'].items():
                        self.assertEqual(next_catalog['tables'][name]['rows'], [])
                        if 'Replace' in change:
                            values = change['Replace']['values']
                        else:
                            kind = 'Keep' if 'Keep' in change else 'Append'
                            old = catalog['tables'][name]['rows']
                            self.assertEqual(len(old), change[kind]['expected_rows'])
                            values = old + change[kind].get('values', [])
                        next_catalog['tables'][name]['rows'] = values
                    catalog = next_catalog
                previous = sequence
                records.append((offset, end, sequence, copy.deepcopy(catalog)))
            offset = end
        self.assertEqual(offset, len(data))
        return records

    def latest_catalog(self, root, filename):
        records = self.catalog_records(root, filename)
        self.assertTrue(records)
        return records[-1][3]

    def last_delta(self, root, offset=40, end=None):
        data = self.file(root, 'wal').read_bytes()[:end]
        while offset < len(data):
            last = offset
            length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
            offset += 56 + length
        self.assertEqual(offset, len(data))
        self.assertEqual(data[last:last + 8], b'SQDEL001')
        sequence = struct.unpack('!Q', data[last + 8:last + 16])[0]
        return data, last, sequence, json.loads(data[last + 56:])

    def rewrite_last_delta(self, root, mutate):
        data, last, sequence, delta = self.last_delta(root)
        mutate(delta['catalog'])
        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))

    def test_delta_append_omits_unchanged_rows_and_survives_restart(self):
        root = self.copy('delta-small-append')
        server = self.start(root, checkpoint=1000)
        self.ok(server, 'CREATE TABLE unchanged (n int, label text)')
        label = 'unchanged-payload-' + 'x' * 500
        with server.client() as sock:
            sock.sendall(packet(b'Q', b'COPY unchanged FROM STDIN\0'))
            self.assertEqual(message(sock)[0], b'G')
            data = ''.join(f'{i}\t{label}\n' for i in range(1000)).encode()
            for offset in range(0, len(data), 65536):
                sock.sendall(packet(b'd', data[offset:offset + 65536]))
            sock.sendall(packet(b'c'))
            result = until_ready(sock)
            self.assertFalse(any(tag == b'E' for tag, _ in result), result)
        before = self.file(root, 'wal').stat().st_size
        self.ok(server, "INSERT INTO ledger VALUES (2, 'delta')")
        server.kill()
        data, last, _, delta = self.last_delta(root)
        self.assertEqual(last, before)
        self.assertLess(len(data) - last, 8192)
        self.assertNotIn(label.encode(), data[last:])
        self.assertEqual(delta['rows']['unchanged'], {'Keep': {'expected_rows': 1000}})
        self.assertEqual(delta['rows']['ledger'], {'Append': {
            'expected_rows': 1, 'values': [[{'Integer': 2}, {'Text': 'delta'}]]}})
        self.assertTrue(all(table['rows'] == [] for table in delta['catalog']['tables'].values()))
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'), '1|seed\n2|delta\n')
        self.assertEqual(self.ok(restored, 'SELECT n FROM unchanged ORDER BY n'),
                         ''.join(f'{i}\n' for i in range(1000)))

    def test_delta_catalog_replacement_and_sequence_metadata_replay(self):
        root = self.copy('delta-replacement')
        server = self.start(root, checkpoint=1000)
        with server.client() as sock:
            for sql in ['BEGIN', 'DROP TABLE ledger', 'CREATE TABLE ledger (n int, label text)',
                        "INSERT INTO ledger VALUES (9, 'replacement')", 'COMMIT']:
                sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                result = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
        _, _, _, delta = self.last_delta(root)
        self.assertEqual(delta['rows']['ledger'], {'Replace': {
            'values': [[{'Integer': 9}, {'Text': 'replacement'}]]}})
        self.ok(server, 'CREATE SEQUENCE ids START 17')
        self.assertEqual(self.ok(server, "SELECT nextval('ids')"), '17\n')
        _, _, _, delta = self.last_delta(root)
        self.assertEqual(delta['rows']['ledger'], {'Keep': {'expected_rows': 1}})
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger'), '9|replacement\n')
        self.assertEqual(self.ok(restored, "SELECT nextval('ids')"), '18\n')

    def test_delta_invalid_payloads_fail_with_valid_checksums(self):
        base = self.copy('delta-invalid-base')
        server = self.start(base, checkpoint=1000)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'candidate')")
        server.kill()
        mutations = [
            ('base-sequence', lambda d: d.update(base_sequence=d['base_sequence'] - 1)),
            ('missing-row-operation', lambda d: d['rows'].pop('ledger')),
            ('extra-row-operation', lambda d: d['rows'].update(ghost={'Replace': {'values': []}})),
            ('nonempty-schema-rows', lambda d: d['catalog']['tables']['ledger'].update(rows=[[{'Integer': 9}, {'Text': 'hidden'}]])),
            ('wrong-append-length', lambda d: d['rows']['ledger']['Append'].update(expected_rows=0)),
            ('wrong-row-value', lambda d: d['rows']['ledger']['Append'].update(values=[[{'Text': 'wrong'}, {'Text': 'type'}]])),
            ('row-width', lambda d: d['rows']['ledger']['Append'].update(values=[[{'Integer': 2}]])),
            ('unknown-field', lambda d: d.update(ignored=True)),
            ('unknown-operation-field', lambda d: d['rows']['ledger']['Append'].update(ignored=True)),
            ('unknown-operation', lambda d: d['rows'].update(ledger={'Ignore': {}})),
            ('changed-relation-identity', lambda d: d['catalog']['relation_oids'].update(ledger=d['catalog']['relation_oids']['ledger'] + 1)),
            ('wrong-keep-length', lambda d: d['rows'].update(ledger={'Keep': {'expected_rows': 0}})),
        ]
        for label, mutate in mutations:
            with self.subTest(case=label):
                root = self.path / label
                shutil.copytree(base, root)
                data, last, sequence, delta = self.last_delta(root)
                mutate(delta)
                self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                self.fails_startup(root, '')

    def test_delta_cannot_replace_a_checkpoint_snapshot(self):
        root = self.copy('delta-checkpoint')
        data, last, sequence, delta = self.last_delta(root)
        checkpoint = self.file(root, 'wal').with_name('checkpoint')
        checkpoint.write_bytes(b'SQCHK001' + data[8:40] + self.record(b'SQDEL001', sequence, delta))
        checkpoint.chmod(0o600)
        self.fails_startup(root, '')

    def test_legacy_snapshot_wal_can_be_followed_by_delta_records(self):
        root = self.copy('legacy-then-delta')
        self.rewrite_catalog_records(root, 'wal', lambda catalog: None)
        legacy_size = self.file(root, 'wal').stat().st_size
        server = self.start(root, checkpoint=1000)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'new-format')")
        server.kill()
        _, last, _, delta = self.last_delta(root)
        self.assertEqual(last, legacy_size)
        self.assertEqual(delta['rows']['ledger']['Append']['expected_rows'], 1)
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'), '1|seed\n2|new-format\n')

    def test_checkpoint_seeds_delta_replay_and_stale_delta_is_validated(self):
        root = self.copy('checkpoint-followed-by-delta')
        server = self.start(root, checkpoint=1)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'checkpointed')")
        server.kill()
        server = self.start(root, checkpoint=1000)
        self.ok(server, "INSERT INTO ledger VALUES (3, 'after-checkpoint')")
        server.kill()
        catalog = self.latest_catalog(root, 'wal')
        self.assertEqual(len(catalog['tables']['ledger']['rows']), 3)
        data, last, sequence, delta = self.last_delta(root)
        # Model a durable checkpoint installed before WAL truncation: its
        # complete delta remains, but must not append a second time on restart.
        checkpoint = self.file(root, 'checkpoint')
        checkpoint.write_bytes(checkpoint.read_bytes()[:40] + self.record(b'SQREC001', sequence, catalog))
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'),
                         '1|seed\n2|checkpointed\n3|after-checkpoint\n')
        restored.kill()
        # Being covered by that checkpoint does not permit an unknown payload
        # to bypass decoding/validation, even with a recomputed checksum.
        delta['ignored'] = True
        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
        self.fails_startup(root, '')

    def test_delta_missing_duplicated_and_reordered_predecessors_fail(self):
        base = self.copy('delta-chain-base')
        server = self.start(base, checkpoint=1000)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'second')")
        self.ok(server, "INSERT INTO ledger VALUES (3, 'third')")
        server.kill()
        data = self.file(base, 'wal').read_bytes()
        records = self.catalog_records(base, 'wal')
        penultimate, final = records[-2:]
        prefix = data[:penultimate[0]]
        first = data[penultimate[0]:penultimate[1]]
        second = data[final[0]:final[1]]
        for label, suffix in [('missing', second), ('duplicate', first + first + second),
                              ('reordered', second + first)]:
            with self.subTest(case=label):
                root = self.path / f'delta-chain-{label}'
                shutil.copytree(base, root)
                self.file(root, 'wal').write_bytes(prefix + suffix)
                self.fails_startup(root, '')

    def test_sequence_definitions_and_namespace_survive_recovery(self):
        from sequence_cases import DEFINITIONS, identifier

        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                root = self.copy(f'sequence-recovery-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                expected = {name: definition for name, _, definition in DEFINITIONS}
                for _, sql, _ in DEFINITIONS:
                    self.ok(server, sql)
                # Keep one connection alive so killing the server tests an actual
                # uncommitted catalog, not psql's automatic disconnect rollback.
                client = server.client()
                self.addCleanup(client.close)
                for sql in ['BEGIN', 'DROP SEQUENCE seq_desc', 'CREATE SEQUENCE sequence_uncommitted START 5']:
                    client.sendall(packet(b'Q', sql.encode() + b'\0'))
                    messages = until_ready(client)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                server.kill()
                self.assertEqual(self.latest_catalog(root, filename)['sequences'], expected)

                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE sequence_uncommitted (n int)')
                self.ok(server, 'DROP TABLE sequence_uncommitted')
                with server.client() as sock:
                    for sql in ['BEGIN', 'DROP SEQUENCE seq_desc', 'ROLLBACK']:
                        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                        messages = until_ready(sock)
                        self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                self.assertNotEqual(server.query('CREATE TABLE seq_desc (n int)').returncode, 0)
                self.ok(server, 'DROP SEQUENCE seq_explicit')
                self.ok(server, 'CREATE TABLE seq_explicit (n int)')
                self.ok(server, 'INSERT INTO seq_explicit VALUES (42)')
                server.kill()
                expected.pop('seq_explicit')
                self.assertEqual(self.latest_catalog(root, filename)['sequences'], expected)

                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT n FROM seq_explicit'), '42\n')
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger'), '1|seed\n')
                for name in expected:
                    self.ok(server, f'DROP SEQUENCE public.{identifier(name)}')
                server.kill()
                self.assertEqual(self.latest_catalog(root, filename)['sequences'], {})

    def test_primary_key_corruption_rejected(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'key-corruption-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE keyed (id int)')
            self.ok(server, 'INSERT INTO keyed VALUES (1),(2)')
            self.ok(server, 'ALTER TABLE keyed ADD PRIMARY KEY (id)')
            server.kill()
            for case in ['empty', 'duplicate_column', 'missing_column', 'not_null', 'duplicate_row', 'missing_identity']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'key-corruption-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        table = catalog.get('tables', {}).get('keyed', {})
                        key = table.get('primary_key')
                        if key is None:
                            return
                        if case == 'empty':
                            key['columns'] = []
                        elif case == 'duplicate_column':
                            key['columns'] = [0, 0]
                        elif case == 'missing_column':
                            key['columns'] = [1]
                        elif case == 'not_null':
                            table['not_null'] = []
                            table['not_null_names'] = {}
                        elif case == 'duplicate_row':
                            table['rows'][1] = table['rows'][0]
                        else:
                            catalog['relation_oids'].pop('keyed_pkey')

                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, '')

    def test_primary_keys_survive_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'primary-keys-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE keyed (a int,b int)')
                self.ok(server, 'INSERT INTO keyed VALUES (1,1),(1,2)')
                self.ok(server, 'ALTER TABLE keyed ADD CONSTRAINT keyed_pkey PRIMARY KEY (a,b)')
                identity = self.ok(server, "SELECT 'keyed_pkey'::regclass::oid")
                client = server.client()
                self.addCleanup(client.close)
                for sql in ['BEGIN', 'ALTER TABLE keyed DROP CONSTRAINT keyed_pkey',
                            'INSERT INTO keyed VALUES (1,1)']:
                    client.sendall(packet(b'Q', sql.encode() + b'\0'))
                    messages = until_ready(client)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'keyed_pkey'::regclass::oid"), identity)
                self.assertEqual(self.ok(server, 'SELECT * FROM keyed ORDER BY a,b'), '1|1\n1|2\n')
                self.assertNotEqual(server.query('INSERT INTO keyed VALUES (2,1),(1,1)').returncode, 0)
                self.assertNotEqual(server.query('INSERT INTO keyed VALUES (NULL,3)').returncode, 0)
                self.assertEqual(self.ok(server, 'SELECT * FROM keyed ORDER BY a,b'), '1|1\n1|2\n')
                self.ok(server, 'INSERT INTO keyed VALUES (2,1)')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertNotEqual(server.query('INSERT INTO keyed VALUES (2,1)').returncode, 0)
                self.ok(server, 'ALTER TABLE keyed DROP CONSTRAINT keyed_pkey')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO keyed VALUES (2,1)')
                self.assertNotEqual(server.query('INSERT INTO keyed VALUES (NULL,1)').returncode, 0)
                self.assertNotEqual(server.query("SELECT 'keyed_pkey'::regclass").returncode, 0)
                self.ok(server, 'CREATE TABLE keyed_pkey (id int)')
                server.kill()

    def test_unique_index_corruption_rejected(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'index-corruption-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE indexed (id int)')
            self.ok(server, 'INSERT INTO indexed VALUES (1),(2),(NULL),(NULL)')
            self.ok(server, 'CREATE UNIQUE INDEX ON indexed (id)')
            server.kill()
            for case in ['empty', 'missing_column', 'too_wide', 'duplicate_row',
                         'equal_nulls', 'missing_identity', 'duplicate_index']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'index-corruption-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        table = catalog.get('tables', {}).get('indexed', {})
                        if not table.get('unique_indexes'):
                            return
                        index = table['unique_indexes'][0]
                        if case == 'empty':
                            index['columns'] = []
                        elif case == 'missing_column':
                            index['columns'] = [1]
                        elif case == 'too_wide':
                            index['columns'] = [0] * 33
                        elif case == 'duplicate_row':
                            table['rows'][1] = table['rows'][0]
                        elif case == 'equal_nulls':
                            index['nulls_not_distinct'] = True
                        elif case == 'missing_identity':
                            catalog['relation_oids'].pop(index['name'])
                        else:
                            table['unique_indexes'].append(index)

                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, '')

    def test_brin_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'brin-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE events (id int, ts timestamp)')
            self.ok(server, "INSERT INTO events VALUES (1,'1999-12-31 23:59:59.999999')")
            self.ok(server, 'CREATE INDEX ON events USING brin (ts)')
            self.ok(server, "INSERT INTO events VALUES (2,NULL),(3,'2000-01-01 00:00:00.000002')")
            server.kill()
            for case in ['missing', 'extra', 'minimum', 'maximum', 'all_null', 'no_nulls', 'wrong_type', 'outside']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'brin-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['events']['brin_indexes'][0]
                        ranges = index['ranges']
                        self.assertEqual(ranges, [{'bounds': [-1, 2], 'has_nulls': True}])
                        if case == 'missing':
                            ranges.clear()
                        elif case == 'extra':
                            ranges.append(ranges[0])
                        elif case == 'minimum':
                            ranges[0]['bounds'][0] = 0
                        elif case == 'maximum':
                            ranges[0]['bounds'][1] = 3
                        elif case == 'all_null':
                            ranges[0]['bounds'] = None
                        elif case == 'no_nulls':
                            ranges[0]['has_nulls'] = False
                        else:
                            index['column'] = 0 if case == 'wrong_type' else 2

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'recover database')

    def test_brin_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'brin-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE events (ts timestamp, tz timestamptz)')
                self.ok(server, 'INSERT INTO events VALUES ' + ','.join(['(NULL,NULL)'] * 127))
                self.ok(server, 'CREATE INDEX local_time ON events USING brin (ts)')
                self.ok(server, 'CREATE INDEX instant ON events USING brin (tz)')
                identity = "SELECT 'local_time'::regclass::oid, 'instant'::regclass::oid"
                oid = self.ok(server, identity)
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, identity), oid)
                self.ok(server, "INSERT INTO events VALUES ('1999-12-31 23:59:59.999999','2000-01-01 01:00:00+01'),"
                                "(NULL,'1999-12-31 23:59:59Z')")
                server.kill()
                server = self.start(root, checkpoint=1)
                self.assertEqual(self.ok(server, identity), oid)
                self.ok(server, "INSERT INTO events VALUES (NULL,'2000-01-01 00:00:01Z')")
                server.kill()
                table = self.latest_catalog(root, 'checkpoint')['tables']['events']
                self.assertEqual(len(table['rows']), 130)
                summaries = {index['name']: index['ranges'] for index in table['brin_indexes']}
                self.assertEqual(summaries, {
                    'local_time': [{'bounds': [-1, -1], 'has_nulls': True},
                                   {'bounds': None, 'has_nulls': True}],
                    'instant': [{'bounds': [0, 0], 'has_nulls': True},
                                {'bounds': [-1000000, 1000000], 'has_nulls': False}],
                })

    def test_gin_array_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'gin-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE lists (ids bigint[])')
            self.ok(server, "INSERT INTO lists VALUES ('{1,1}')")
            self.ok(server, 'CREATE INDEX ON lists USING gin (ids)')
            self.ok(server, "INSERT INTO lists VALUES ('{2,NULL}'),('{}'),(NULL)")
            server.kill()
            for case in ['missing', 'out_of_range', 'duplicate', 'old_key', 'new_key', 'column']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'gin-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['lists']['gin_indexes'][0]
                        entries = index['postings']
                        self.assertEqual(entries, [[{'Integer': 1}, 0], [{'Integer': 2}, 1],
                                                   ['NullElement', 1], ['EmptyArray', 2], ['NullArray', 3]])
                        if case == 'missing':
                            entries.pop()
                        elif case == 'out_of_range':
                            entries[-1][1] = 4
                        elif case == 'duplicate':
                            entries.append(entries[-1])
                        elif case == 'old_key':
                            entries[0][0]['Integer'] = 0
                        elif case == 'new_key':
                            entries[1][0]['Integer'] = 3
                        else:
                            index['column'] = 1

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'GIN')

    def test_gin_array_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'gin-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE lists (ids bigint[])')
                self.ok(server, "INSERT INTO lists VALUES ('{4,4,NULL}'),('{}'),(NULL)")
                self.ok(server, 'CREATE INDEX ON lists USING gin (ids)')
                oid = self.ok(server, "SELECT 'lists_ids_idx'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'lists_ids_idx'::regclass::oid"), oid)
                self.ok(server, "INSERT INTO lists VALUES ('{1,4}')")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT ids FROM lists ORDER BY ids'), '{}\n{1,4}\n{4,4,NULL}\n\n')
                self.ok(server, 'DROP INDEX lists_ids_idx')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE lists_ids_idx (id int)')
                server.kill()

    def test_partial_index_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'partial-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE INDEX subset ON ledger (n) WHERE n > 0')
            self.ok(server, "INSERT INTO ledger VALUES (0,'excluded'),(2,'included')")
            server.kill()
            for case in ['missing_old', 'missing_new', 'extra', 'predicate', 'volatile']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'partial-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['ledger']['ordered_indexes'][0]
                        self.assertEqual(index['positions'], [0, 2])
                        if case == 'missing_old':
                            index['positions'] = [2]
                        elif case == 'missing_new':
                            index['positions'] = [0]
                        elif case == 'extra':
                            index['positions'] = [1, 0, 2]
                        elif case == 'predicate':
                            index['predicate'] = 'n < 0'
                        else:
                            index['predicate'] = 'CURRENT_TIMESTAMP IS NOT NULL'

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'immutable' if case == 'volatile' else 'membership')

    def test_md5_unique_index_corruption(self):
        cases = {
            'empty': [],
            'outside': [4],
            'repeated': [1, 1],
            'unsorted': [3, 1],
            'integer': [0],
            'overlap': [1, 2, 3],
        }
        for checkpoint in [1, 1000]:
            base = self.copy(f'md5-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE links (url varchar, tenant int, site text, label text)')
            self.ok(server, "INSERT INTO links VALUES ('/a',1,'West','one')")
            self.ok(server, 'CREATE UNIQUE INDEX ON links (tenant,md5(url),lower(site),md5(label))')
            self.ok(server, "INSERT INTO links VALUES ('/b',1,'WEST','two')")
            server.kill()
            for case, positions in cases.items():
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'md5-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['links']['unique_indexes'][0]
                        self.assertEqual(index['md5_keys'], [1, 3])
                        self.assertEqual(index['lower_keys'], [2])
                        index['md5_keys'] = positions

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        self.rewrite_last_delta(root, mutate)
                    self.fails_startup(root, 'recover database')

    def test_md5_unique_index_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'md5-unique-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE links (site text, url varchar, active bool)')
                self.ok(server, "INSERT INTO links VALUES ('West','/A',true),('west','/A',false)")
                self.ok(server, 'CREATE UNIQUE INDEX live_links ON links (lower(site),md5((url)::text)) WHERE active')
                oid = self.ok(server, "SELECT 'live_links'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'live_links'::regclass::oid"), oid)
                result = server.query("INSERT INTO links VALUES ('WEST','/A',true)")
                self.assertNotEqual(result.returncode, 0)
                self.ok(server, "INSERT INTO links VALUES ('west','/a',true),('WEST','/a',NULL)")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                result = server.query("INSERT INTO links VALUES ('east','/b',true),('West','/a',true)")
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.ok(server, 'SELECT url FROM links ORDER BY url'), '/A\n/A\n/a\n/a\n')
                self.ok(server, 'DROP INDEX live_links')
                self.ok(server, "INSERT INTO links VALUES ('West','/a',true)")
                server.kill()

    def test_lower_unique_index_corruption(self):
        cases = {
            'empty': [],
            'outside': [4],
            'repeated': [1, 1],
            'unsorted': [2, 1],
            'integer': [0],
            'collision': [1, 2, 3],
        }
        for checkpoint in [1, 1000]:
            base = self.copy(f'lower-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE jobs (name varchar, tenant int, site text, code text)')
            self.ok(server, "INSERT INTO jobs VALUES ('Build',1,'West','A')")
            self.ok(server, 'CREATE UNIQUE INDEX ON jobs (tenant,lower(name),lower(site),code)')
            self.ok(server, "INSERT INTO jobs VALUES ('build',1,'WEST','a')")
            server.kill()
            for case, positions in cases.items():
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'lower-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['jobs']['unique_indexes'][0]
                        self.assertEqual(index['lower_keys'], [1, 2])
                        index['lower_keys'] = positions

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        self.rewrite_last_delta(root, mutate)
                    self.fails_startup(root, 'recover database')

    def test_lower_unique_index_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'lower-unique-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE jobs (name varchar, tenant int, active bool)')
                self.ok(server, "INSERT INTO jobs VALUES ('Build',1,true),('BUILD',1,false)")
                self.ok(server, 'CREATE UNIQUE INDEX live_jobs ON jobs (tenant,lower((name)::text)) WHERE active')
                oid = self.ok(server, "SELECT 'live_jobs'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'live_jobs'::regclass::oid"), oid)
                self.assertNotEqual(server.query("INSERT INTO jobs VALUES ('build',1,true)").returncode, 0)
                self.ok(server, "INSERT INTO jobs VALUES ('bUild',2,true),('build',1,false)")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                result = server.query("INSERT INTO jobs VALUES ('other',2,true),('BUILD',2,true)")
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.ok(server, 'SELECT name FROM jobs ORDER BY name'), 'BUILD\nBuild\nbUild\nbuild\n')
                self.ok(server, 'DROP INDEX live_jobs')
                self.ok(server, "INSERT INTO jobs VALUES ('build',1,true)")
                server.kill()

    def test_partial_unique_index_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'partial-unique-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE jobs (id int, active bool)')
            self.ok(server, 'INSERT INTO jobs VALUES (1,true),(1,false),(1,NULL)')
            self.ok(server, 'CREATE UNIQUE INDEX ON jobs (id) WHERE active')
            server.kill()
            for case, predicate in enumerate(['true', 'missing', 'id', 'CURRENT_TIMESTAMP IS NULL', 'active AND']):
                with self.subTest(checkpoint=checkpoint, predicate=predicate):
                    root = self.path / f'partial-unique-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        table = catalog.get('tables', {}).get('jobs', {})
                        for index in table.get('unique_indexes', []):
                            index['predicate'] = predicate

                    self.rewrite_catalog_records(root, 'checkpoint' if checkpoint == 1 else 'wal', mutate)
                    self.fails_startup(root, '')

    def test_partial_unique_index_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'partial-unique-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE jobs (id int, active bool)')
                self.ok(server, 'INSERT INTO jobs VALUES (1,false),(1,NULL)')
                self.ok(server, 'CREATE UNIQUE INDEX live_jobs ON jobs (id) WHERE active')
                oid = self.ok(server, "SELECT 'live_jobs'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'live_jobs'::regclass::oid"), oid)
                self.ok(server, 'INSERT INTO jobs VALUES (1,true),(1,false)')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertNotEqual(server.query('INSERT INTO jobs VALUES (2,true),(1,true)').returncode, 0)
                self.assertEqual(self.ok(server, 'SELECT id FROM jobs'), '1\n1\n1\n1\n')
                self.ok(server, 'DROP INDEX live_jobs')
                self.ok(server, 'INSERT INTO jobs VALUES (1,true)')
                server.kill()

    def test_partial_unique_index_publication_faults(self):
        self.check_key_publication('live_n', 'CREATE UNIQUE INDEX live_n ON ledger (n) WHERE n > 0',
                                   'DROP INDEX live_n')

    def test_partial_index_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'partial-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE visits (id int, status int)')
                self.ok(server, 'INSERT INTO visits VALUES (2,NULL),(1,400),(3,200)')
                self.ok(server, 'CREATE INDEX ON visits (id) WHERE status >= 400')
                oid = self.ok(server, "SELECT 'visits_id_idx'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'visits_id_idx'::regclass::oid"), oid)
                self.ok(server, 'INSERT INTO visits VALUES (4,503),(0,NULL)')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT id FROM visits ORDER BY id'), '0\n1\n2\n3\n4\n')
                self.ok(server, 'DROP INDEX visits_id_idx')
                server.kill()

    def test_partial_index_publication_faults(self):
        self.check_key_publication('subset', 'CREATE INDEX subset ON ledger (n) WHERE n > 1',
                                   'DROP INDEX subset', unique=False)

    def test_include_inet_order_against_postgres(self):
        from copy_cases import copy as copy_rows, error_code, query
        from search_path_reference import NamedClient, rows
        from transaction_timeout_reference import reference

        pg = reference(self.path)
        self.addCleanup(pg.kill)
        root = self.copy('include-inet')
        server = self.start(root, checkpoint=1)
        for port in [pg.port, server.port]:
            client = NamedClient(port)
            self.addCleanup(client.close)
            for sql in [
                'CREATE TABLE nets (pos int, address inet, label text)',
                "INSERT INTO nets VALUES (0,'::1','z'),(1,'10.2.3.4/8','net'),(2,NULL,'none')",
                'CREATE INDEX covering ON nets (address) INCLUDE (pos,label)',
            ]:
                self.assertIsNone(error_code(query(client, sql)))
            data = b'3\t10.0.0.1\thost\n4\t::1\ta\n5\t10.0.0.0/8\tother\n'
            self.assertIsNone(error_code(copy_rows(client, 'nets', data, chunk=1)))
            if port == pg.port:
                events = query(client, 'SELECT pos,label FROM nets ORDER BY address,pos')
                self.assertIsNone(error_code(events))
                expected = rows(events)
        server.kill()
        index = self.latest_catalog(root, 'checkpoint')['tables']['nets']['ordered_indexes'][0]
        self.assertEqual(index['positions'], [int(pos) for pos, _ in expected])
        self.assertEqual(index['include']['payloads'],
                         [[{'Integer': int(pos)}, {'Text': label}] for pos, label in expected])

    def test_include_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'include-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE visits (k int, label text, address inet, score int)')
                self.ok(server, "INSERT INTO visits VALUES (2,'z','10.0.0.1',65),(1,NULL,NULL,55)")
                self.ok(server, 'CREATE INDEX ON visits (k DESC) INCLUDE (label,address) WHERE score > 55')
                oid = self.ok(server, "SELECT 'visits_k_label_address_idx'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'visits_k_label_address_idx'::regclass::oid"), oid)
                self.ok(server, "INSERT INTO visits VALUES (3,NULL,'::1',60),(2,'a',NULL,66),(4,'x',NULL,NULL)")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT k FROM visits ORDER BY k'), '1\n2\n2\n3\n4\n')
                self.ok(server, 'DROP INDEX visits_k_label_address_idx')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE visits_k_label_address_idx (id int)')
                server.kill()

    def test_include_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'include-corruption-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE INDEX covering ON ledger (n DESC) INCLUDE (label) WHERE n > 0')
            self.ok(server, "INSERT INTO ledger VALUES (0,'skip'),(2,'next')")
            server.kill()
            for case in ['old', 'new', 'reordered', 'length', 'width', 'column', 'empty']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'include-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['ledger']['ordered_indexes'][0]
                        self.assertEqual(index['positions'], [2, 0])
                        included = index['include']
                        values = included['payloads']
                        self.assertEqual(values, [[{'Text': 'next'}], [{'Text': 'seed'}]])
                        if case == 'old':
                            values[1][0]['Text'] = 'changed'
                        elif case == 'new':
                            values[0][0]['Text'] = 'changed'
                        elif case == 'reordered':
                            values.reverse()
                        elif case == 'length':
                            values.pop()
                        elif case == 'width':
                            values[0].append('Null')
                        elif case == 'column':
                            included['columns'] = [2]
                        else:
                            included['columns'] = []

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'INCLUDE')

    def test_include_publication_faults(self):
        self.check_key_publication('covering', 'CREATE INDEX covering ON ledger (n DESC) INCLUDE (label)',
                                   'DROP INDEX covering', unique=False)

    def test_btree_key_order_against_postgres(self):
        from copy_cases import query, copy as copy_rows, error_code
        from search_path_reference import NamedClient, rows
        from transaction_timeout_reference import reference

        pg = reference(self.path)
        self.addCleanup(pg.kill)
        root = self.copy('key-order')
        server = self.start(root, checkpoint=1)
        orders = ['ASC', 'DESC', 'ASC NULLS FIRST', 'DESC NULLS LAST']
        keys = {f'key_{i}_{j}': f'a {first}, b {second}'
                for i, first in enumerate(orders) for j, second in enumerate(orders)}
        for port in [pg.port, server.port]:
            client = NamedClient(port)
            self.addCleanup(client.close)
            for sql in ['CREATE TABLE pairs (pos int, a int, b int, keep bool)',
                        'INSERT INTO pairs VALUES (0,2,NULL,true),(1,1,2,true),(2,NULL,2,true),(3,2,2,false)']:
                self.assertIsNone(error_code(query(client, sql)))
            for name, order in keys.items():
                sql = f'CREATE INDEX {name} ON pairs ( {order} ) WHERE keep'
                self.assertIsNone(error_code(client.named_parse(sql, name)))
                self.assertIsNone(error_code(client.named_bind(name)))
                self.assertIsNone(error_code(client.named_execute()))
                client.sync()
            self.assertIsNone(error_code(query(client, 'INSERT INTO pairs VALUES (4,1,2,true),(5,1,3,true),(6,1,NULL,true)')))
            self.assertIsNone(error_code(copy_rows(client, 'pairs', b'7\t2\t4\tt\n8\t\\N\t\\N\tt\n9\t1\t0\t\\N\n', chunk=1)))
            if port == pg.port:
                expected = {}
                for name, order in keys.items():
                    result = query(client, f'SELECT pos FROM pairs WHERE keep ORDER BY {order}, pos')
                    self.assertIsNone(error_code(result))
                    expected[name] = [int(row[0]) for row in rows(result)]
        server.kill()
        table = self.latest_catalog(root, 'checkpoint')['tables']['pairs']
        actual = {index['name']: index['positions'] for index in table['ordered_indexes']}
        self.assertEqual(actual, expected)
        self.assertNotIn('order', table['ordered_indexes'][0])

    def test_btree_key_order_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'order-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE INDEX ON ledger (n DESC NULLS LAST, label ASC NULLS FIRST)')
                self.ok(server, "INSERT INTO ledger VALUES (2,NULL),(NULL,'last'),(2,'two')")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, "INSERT INTO ledger VALUES (3,'first'),(2,NULL)")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'ledger_n_label_idx'::regclass"), 'ledger_n_label_idx\n')
                server.kill()

    def test_btree_key_order_corruption(self):
        for checkpoint in [1, 1000]:
            base = self.copy(f'order-invalid-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE INDEX by_n ON ledger (n DESC, label ASC)')
            self.ok(server, "INSERT INTO ledger VALUES (2,'two'),(NULL,'empty')")
            server.kill()
            for case in ['width', 'direction', 'nulls', 'missing']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'order-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        index = catalog['tables']['ledger']['ordered_indexes'][0]
                        self.assertEqual(index['positions'], [2, 1, 0])
                        if case == 'width':
                            index['order'].pop()
                        elif case == 'direction':
                            index['order'][0]['descending'] = False
                        elif case == 'nulls':
                            index['order'][0]['nulls_first'] = False
                        else:
                            del index['order']

                    if checkpoint == 1:
                        self.rewrite_catalog_records(root, 'checkpoint', mutate)
                    else:
                        data, last, sequence, delta = self.last_delta(root)
                        mutate(delta['catalog'])
                        self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                    self.fails_startup(root, 'invalid btree index')

    def test_btree_key_order_publication_faults(self):
        self.check_key_publication('by_n', 'CREATE INDEX by_n ON ledger (n DESC)',
                                   'DROP INDEX by_n', unique=False)

    def test_ordered_index_delta_corruption(self):
        base = self.copy('index-delta')
        server = self.start(base, checkpoint=1000)
        self.ok(server, 'CREATE INDEX ON ledger (n)')
        self.ok(server, "INSERT INTO ledger VALUES (3,'last'),(0,'first')")
        server.kill()
        data, last, sequence, delta = self.last_delta(base)
        index = delta['catalog']['tables']['ledger']['ordered_indexes'][0]
        self.assertEqual(index['positions'], [2, 0, 1])
        for positions, error in [
            ([2, 1], 'invalid delta index length'),
            ([2, 0, 0], 'invalid delta index position'),
            ([2, 3, 1], 'invalid delta index position'),
            ([1, 0, 2], 'invalid delta catalog'),
            ([0, 2, 1], 'invalid replayed catalog'),
        ]:
            with self.subTest(positions=positions):
                root = self.path / f'bad-index-{positions}'
                shutil.copytree(base, root)
                index['positions'] = positions
                self.file(root, 'wal').write_bytes(data[:last] + self.record(b'SQDEL001', sequence, delta))
                self.fails_startup(root, error)

    def test_ordered_index_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'ordered-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE visits (id int)')
                self.ok(server, 'INSERT INTO visits VALUES (2),(NULL),(2)')
                self.ok(server, 'CREATE INDEX ON visits (id)')
                oid = self.ok(server, "SELECT 'visits_id_idx'::regclass::oid")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT 'visits_id_idx'::regclass::oid"), oid)
                self.ok(server, 'INSERT INTO visits VALUES (1),(2)')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT id FROM visits ORDER BY id'), '1\n2\n2\n2\n\n')
                self.ok(server, 'DROP INDEX visits_id_idx')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE visits_id_idx (id int)')
                server.kill()

    def test_unique_indexes_survive_recovery(self):
        for checkpoint in [1, 1000]:
            for nulls_equal in [False, True]:
                with self.subTest(checkpoint=checkpoint, nulls_equal=nulls_equal):
                    root = self.copy(f'unique-{checkpoint}-{nulls_equal}')
                    server = self.start(root, checkpoint=checkpoint)
                    self.ok(server, 'CREATE TABLE indexed (a int,b int)')
                    self.ok(server, 'INSERT INTO indexed VALUES (1,1)')
                    suffix = ' NULLS NOT DISTINCT' if nulls_equal else ''
                    self.ok(server, 'CREATE UNIQUE INDEX ON indexed (a,b)' + suffix)
                    identity = self.ok(server, "SELECT 'indexed_a_b_idx'::regclass::oid")
                    with server.client() as client:
                        for sql in ['BEGIN', 'DROP INDEX indexed_a_b_idx',
                                    'CREATE UNIQUE INDEX abandoned_index ON ledger (n)',
                                    'INSERT INTO indexed VALUES (1,1)']:
                            client.sendall(packet(b'Q', sql.encode() + b'\0'))
                            events = until_ready(client)
                            self.assertFalse(any(tag == b'E' for tag, _ in events), events)
                        server.kill()
                    server = self.start(root, checkpoint=checkpoint)
                    self.assertEqual(self.ok(server, "SELECT 'indexed_a_b_idx'::regclass::oid"), identity)
                    self.assertNotEqual(server.query("SELECT 'abandoned_index'::regclass").returncode, 0)
                    self.assertEqual(self.ok(server, 'SELECT * FROM indexed'), '1|1\n')
                    self.assertNotEqual(server.query('INSERT INTO indexed VALUES (2,2),(1,1)').returncode, 0)
                    self.assertEqual(self.ok(server, 'SELECT * FROM indexed'), '1|1\n')
                    self.ok(server, 'INSERT INTO indexed VALUES (1,NULL)')
                    duplicate_null = server.query('INSERT INTO indexed VALUES (1,NULL)')
                    self.assertEqual(duplicate_null.returncode == 0, not nulls_equal)
                    server.kill()
                    server = self.start(root, checkpoint=checkpoint)
                    self.assertNotEqual(server.query('INSERT INTO indexed VALUES (1,1)').returncode, 0)
                    self.assertEqual(server.query('INSERT INTO indexed VALUES (1,NULL)').returncode == 0, not nulls_equal)
                    self.ok(server, 'DROP INDEX indexed_a_b_idx')
                    server.kill()
                    server = self.start(root, checkpoint=checkpoint)
                    self.ok(server, 'INSERT INTO indexed VALUES (1,1),(1,NULL)')
                    self.assertNotEqual(server.query("SELECT 'indexed_a_b_idx'::regclass").returncode, 0)
                    self.ok(server, 'CREATE TABLE indexed_a_b_idx (id int)')
                    server.kill()

    def test_view_definitions_and_reads_survive_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'views-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE VIEW ledger_view AS SELECT n, label FROM ledger')
                oid = self.ok(server, "SELECT 'ledger_view'::regclass::oid")
                self.ok(server, "COMMENT ON VIEW ledger_view IS 'retained'")
                self.ok(server, 'CREATE OR REPLACE VIEW ledger_view AS SELECT n, label, 7 AS extra FROM ledger')
                self.ok(server, 'CREATE VIEW outer_view AS SELECT * FROM ledger_view')
                self.ok(server, 'CREATE VIEW limited_view AS SELECT * FROM outer_view ORDER BY n LIMIT 1')
                self.ok(server, 'CREATE VIEW ordered_view AS SELECT DISTINCT * FROM outer_view ORDER BY n DESC')
                self.ok(server, 'CREATE VIEW volatile_view AS SELECT n,gen_random_uuid() AS token FROM ledger_view')
                self.ok(server, "CREATE VIEW deferred_view AS SELECT n,(CASE WHEN n=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM ledger_view ORDER BY n")
                self.ok(server, "INSERT INTO ledger VALUES (2, 'committed')")
                client = server.client()
                self.addCleanup(client.close)
                for sql in ['BEGIN', 'DROP VIEW deferred_view', 'DROP VIEW volatile_view', 'DROP VIEW ordered_view', 'DROP VIEW limited_view', 'DROP VIEW outer_view', 'DROP VIEW ledger_view',
                            'CREATE VIEW abandoned_view AS SELECT n FROM ledger',
                            "INSERT INTO ledger VALUES (3, 'uncommitted')"]:
                    client.sendall(packet(b'Q', sql.encode() + b'\0'))
                    messages = until_ready(client)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                server.kill()

                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT * FROM ledger_view ORDER BY n'),
                                 '1|seed|7\n2|committed|7\n')
                self.assertEqual(self.ok(server, 'SELECT * FROM outer_view ORDER BY n'),
                                 '1|seed|7\n2|committed|7\n')
                self.assertEqual(self.ok(server, 'SELECT * FROM limited_view'), '1|seed|7\n')
                self.assertEqual(self.ok(server, 'SELECT * FROM ordered_view'), '2|committed|7\n1|seed|7\n')
                self.assertEqual(self.ok(server, 'SELECT n,token=token FROM volatile_view ORDER BY n'), '1|t\n2|t\n')
                self.assertEqual(self.ok(server, 'SELECT a.n,b.n,b.token=b.token FROM ledger_view a LEFT JOIN volatile_view b ON a.n=b.n ORDER BY a.n'), '1|1|t\n2|2|t\n')
                self.assertEqual(len(self.ok(server, 'SELECT DISTINCT b.n,b.token FROM ledger_view a JOIN volatile_view b ON true').splitlines()), 2)
                self.assertEqual(len(self.ok(server, 'SELECT DISTINCT b.n,b.token FROM ledger_view a,volatile_view b').splitlines()), 2)
                self.assertEqual(self.ok(server, 'SELECT value FROM deferred_view LIMIT 1'), '10\n')
                self.assertEqual(self.ok(server, 'SELECT a.n,b.value FROM ledger_view a LEFT JOIN deferred_view b ON true LIMIT 1'), '1|10\n')
                self.assertNotEqual(server.query('SELECT a.n,b.value FROM ledger_view a LEFT JOIN deferred_view b ON true LIMIT 2').returncode, 0)
                self.assertEqual(self.ok(server, 'SELECT a.n,b.n FROM ledger_view a JOIN outer_view b ON a.n=b.n ORDER BY a.n'), '1|1\n2|2\n')
                self.assertEqual(self.ok(server, 'SELECT a.n,b.n,b.extra FROM ledger_view a LEFT JOIN outer_view b ON a.n=b.n AND a.n=1 ORDER BY a.n'), '1|1|7\n2||\n')
                self.assertEqual(self.ok(server, 'SELECT a.n,b.extra FROM ledger_view a LEFT JOIN limited_view b ON a.n=b.n ORDER BY a.n'), '1|7\n2|\n')
                self.assertEqual(self.ok(server, 'SELECT a.n,b.n FROM limited_view a JOIN ordered_view b ON a.n=b.n'), '1|1\n')
                self.assertNotEqual(server.query('SELECT value FROM deferred_view OFFSET 1 LIMIT 1').returncode, 0)
                self.assertEqual(self.ok(server, "SELECT 'ledger_view'::regclass::oid"), oid)
                self.assertEqual(self.ok(server, "SELECT description FROM pg_description WHERE classoid=1259::oid AND objoid='ledger_view'::regclass AND objsubid=0"),
                                 'retained\n')
                self.assertNotEqual(server.query('SELECT * FROM abandoned_view').returncode, 0)
                self.assertNotEqual(server.query('DROP TABLE ledger').returncode, 0)
                self.ok(server, "INSERT INTO ledger VALUES (4, 'after restart')")
                self.assertEqual(self.ok(server, 'SELECT n FROM ledger_view ORDER BY n'), '1\n2\n4\n')
                self.assertNotEqual(server.query('DROP VIEW ledger_view').returncode, 0)
                self.ok(server, 'DROP VIEW deferred_view')
                self.ok(server, 'DROP VIEW volatile_view')
                self.ok(server, 'DROP VIEW ordered_view')
                self.ok(server, 'DROP VIEW limited_view')
                self.ok(server, 'DROP VIEW outer_view')
                self.ok(server, 'DROP VIEW ledger_view')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertNotEqual(server.query('SELECT * FROM ledger_view').returncode, 0)
                self.ok(server, 'DROP TABLE ledger')
                server.kill()

    def test_view_corruption_rejected_with_valid_checksums(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'views-corrupt-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            # A self-reference can bind legally to the first column. Redirect
            # ledger's second column to a view with only one output instead.
            self.ok(server, 'CREATE VIEW ledger_view AS SELECT label FROM ledger')
            server.kill()
            for case in ['encoding', 'version', 'dependency', 'descriptor', 'cycle']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'views-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        views = catalog.get('views', {})
                        if 'ledger_view' not in views:
                            return
                        if case == 'encoding':
                            views['ledger_view'] = '{'
                            return
                        definition = json.loads(views['ledger_view'])
                        if case == 'version':
                            definition['version'] = 999
                        elif case == 'dependency':
                            definition['dependencies']['ledger'] = 4294967295
                        elif case == 'descriptor':
                            definition['columns'][0]['name'] = 'wrong'
                        else:
                            definition['dependencies']['ledger'] = catalog['relation_oids']['ledger_view']
                        views['ledger_view'] = json.dumps(definition)

                    self.rewrite_catalog_records(root, filename, mutate)
                    # Re-read the records to check the new checksums before recovery.
                    catalog = self.latest_catalog(root, filename)
                    expected = 'invalid stored catalog'
                    if case == 'cycle':
                        view = json.loads(catalog['views']['ledger_view'])
                        self.assertEqual(view['dependencies']['ledger'],
                                         catalog['relation_oids']['ledger_view'])
                        expected += ': stored view attribute no longer exists'
                    self.fails_startup(root, expected)

    def test_extension_comment_corruption_and_legacy_loading(self):
        from extension_comments import DESCRIPTION
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'comment-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION hstore')
            self.ok(server, "COMMENT ON EXTENSION hstore IS 'saved'")
            server.kill()
            for case, bad in [('empty', ''), ('nul', 'bad\0text'), ('oversized', 'x' * (65536 + 1))]:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'comment-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def mutate(catalog):
                        hstore = (catalog.get('enums') or {}).get('hstore')
                        if hstore is not None:
                            hstore['comment'] = bad
                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, 'invalid stored extension comment')
            root = self.path / f'comment-legacy-{checkpoint}'
            shutil.copytree(base, root)
            def legacy(catalog):
                hstore = (catalog.get('enums') or {}).get('hstore')
                if hstore is not None:
                    hstore.pop('comment', None)
            self.rewrite_catalog_records(root, filename, legacy)
            server = self.start(root, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, DESCRIPTION), 'data type for storing sets of (key, value) pairs\n')
            self.ok(server, 'COMMENT ON EXTENSION hstore IS NULL')
            server.kill()
            server = self.start(root, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, DESCRIPTION), '')
            self.assertEqual(self.ok(server, 'SELECT n FROM ledger'), '1\n')
            server.kill()

    def test_hstore_metadata_corruption_rejected_with_valid_checksums(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'hstore-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION hstore')
            server.kill()
            for case in ['format', 'duplicate', 'missing-function', 'foreign-function', 'type-collision', 'high-water']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'hstore-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def mutate(catalog):
                        registry = catalog.get('enums') or {}
                        hstore = registry.get('hstore')
                        if hstore is None:
                            return
                        if case == 'format':
                            hstore['format'] = 99
                        elif case == 'duplicate':
                            hstore['functions']['hstore_in'] = hstore['type_oid']
                        elif case == 'missing-function':
                            del hstore['functions']['hstore_in']
                        elif case == 'foreign-function':
                            hstore['functions']['unimplemented'] = hstore['functions'].pop('hstore_in')
                        elif case == 'type-collision':
                            hstore['type_oid'] = catalog['relation_oids']['ledger']
                        else:
                            catalog['next_relation_oid'] = hstore['type_oid']
                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, 'invalid stored hstore')

    def test_hstore_stored_values_rejected_with_valid_checksums(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'hstore-values-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE EXTENSION hstore')
            self.ok(server, 'CREATE TABLE hstore_values (data hstore)')
            self.ok(server, "INSERT INTO hstore_values VALUES ('a=>1')")
            server.kill()
            for case in ['wrong-oid', 'duplicate-key', 'unsorted', 'nul']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'hstore-value-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def mutate(catalog):
                        table = catalog['tables'].get('hstore_values')
                        if not table or not table['rows']:
                            return
                        value = table['rows'][0][0]['Hstore']
                        if case == 'wrong-oid':
                            value[0] += 1
                        elif case == 'duplicate-key':
                            value[1].append(['a', '2'])
                        elif case == 'unsorted':
                            value[1] = [['b', None], ['a', None]]
                        else:
                            value[1] = [['a', 'bad\0value']]
                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, '')

    def test_namespace_metadata_corruption_rejected_with_valid_checksums(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'namespace-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE SCHEMA durable')
            server.kill()
            for case in ['version', 'high-water', 'duplicate-oid', 'reserved', 'capacity']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'namespace-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def mutate(catalog):
                        state = catalog.get('namespaces')
                        if not state or 'durable' not in state['entries']:
                            return
                        if case == 'version':
                            state['version'] = 99
                        elif case == 'high-water':
                            state['next_oid'] = state['entries']['durable']
                        elif case == 'duplicate-oid':
                            state['entries']['alias'] = state['entries']['durable']
                        elif case == 'reserved':
                            state['entries']['pg_bad'] = state['entries'].pop('durable')
                        else:
                            state['entries'] = {f's{i}': 16384 + i for i in range(129)}
                            state['next_oid'] = 16384 + 129
                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, 'invalid stored namespace catalog')

    def test_namespace_legacy_catalog_preserves_rows_and_survives_migration(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'namespace-legacy-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO ledger VALUES (2, NULL)')
                server.kill()
                self.rewrite_catalog_records(root, 'checkpoint' if checkpoint == 1 else 'wal',
                                             lambda catalog: catalog.pop('namespaces', None))
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger ORDER BY n'), '1|seed\n2|\n')
                self.ok(server, 'CREATE SCHEMA migrated')
                before = self.ok(server, "SELECT oid FROM pg_namespace WHERE nspname = 'migrated'")
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT oid FROM pg_namespace WHERE nspname = 'migrated'"), before)
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger ORDER BY n'), '1|seed\n2|\n')

    def test_sequence_catalog_corruption_rejected_with_valid_checksum(self):
        changes = {
            'type': ('ty', 'Text'), 'increment': ('increment', 0),
            'bounds': ('min', 32767), 'start': ('start', 0),
            'maximum': ('max', 32768), 'minimum': ('min', -32769),
            'cache-zero': ('cache', 0), 'cache-unsupported': ('cache', 2),
        }
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'sequence-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE SEQUENCE seq_metadata AS smallint')
            server.kill()
            for case in [*changes, 'empty-name', 'table-collision', 'relation-limit']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'sequence-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        sequences = catalog.get('sequences', {})
                        if 'seq_metadata' not in sequences:
                            return
                        definition = sequences['seq_metadata']
                        if case in changes:
                            key, value = changes[case]
                            definition[key] = value
                        elif case == 'relation-limit':
                            catalog['sequences'] = {f'seq_{i}': dict(definition) for i in range(1025)}
                        else:
                            sequences['' if case == 'empty-name' else 'ledger'] = sequences.pop('seq_metadata')

                    self.rewrite_catalog_records(root, filename, mutate)
                    error = 'too many stored relations' if case == 'relation-limit' else 'invalid stored sequence definition'
                    self.fails_startup(root, error)

    def test_legacy_catalog_without_sequences_recovers(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'legacy-sequences-{checkpoint}')
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO ledger VALUES (2, NULL)')
                server.kill()
                self.rewrite_catalog_records(root, filename, lambda catalog: catalog.pop('sequences', None))
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger ORDER BY n'), '1|seed\n2|\n')
                self.ok(server, 'CREATE SEQUENCE legacy_sequence AS integer START 3')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'DROP SEQUENCE legacy_sequence')
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger ORDER BY n'), '1|seed\n2|\n')

    def sequence_query(self, sock, sql):
        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
        messages = until_ready(sock)
        self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
        return [row_values(body) for tag, body in messages if tag == b'D']

    def test_regclass_values_recover_without_retargeting_recreated_names(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'regclass-values-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE rc_target (id int)')
                self.ok(server, 'CREATE TABLE rc_values (id int, target regclass)')
                self.ok(server, "INSERT INTO rc_values VALUES (1,'rc_target'::regclass),(2,'pg_type'::regclass),(3,'4294967295'::regclass),(4,NULL)")
                original_oid = self.ok(server, 'SELECT target::oid FROM rc_values WHERE id=1').strip()
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT target FROM rc_values ORDER BY id'), 'rc_target\npg_type\n4294967295\n\n')
                self.ok(server, 'DROP TABLE rc_target')
                self.assertEqual(self.ok(server, 'SELECT target FROM rc_values WHERE id=1'), original_oid+'\n')
                self.ok(server, 'CREATE TABLE rc_target (id int)')
                self.ok(server, "INSERT INTO rc_values VALUES (5,'rc_target'::regclass)")
                self.assertNotEqual(self.ok(server, 'SELECT target::oid FROM rc_values WHERE id=5').strip(), original_oid)
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT target FROM rc_values WHERE id=1'), original_oid+'\n')
                self.assertEqual(self.ok(server, 'SELECT target FROM rc_values WHERE id=5'), 'rc_target\n')
                self.ok(server, 'CREATE SEQUENCE rc_ids START 50')
                self.ok(server, 'CREATE TABLE rc_generated (id bigint)')
                self.ok(server, 'ALTER SEQUENCE rc_ids OWNED BY rc_generated.id')
                self.ok(server, "ALTER TABLE rc_generated ALTER id SET DEFAULT nextval('public.rc_ids'::regclass)")
                self.ok(server, 'INSERT INTO rc_generated DEFAULT VALUES')
                self.ok(server, "INSERT INTO rc_values VALUES (6,'rc_ids'::regclass)")
                sequence_oid = self.ok(server, 'SELECT target::oid FROM rc_values WHERE id=6').strip()
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO rc_generated DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM rc_generated ORDER BY id'), '50\n51\n')
                self.ok(server, 'DROP TABLE rc_generated')
                self.assertEqual(self.ok(server, 'SELECT target FROM rc_values WHERE id=6'), sequence_oid+'\n')
                self.assertNotEqual(server.query("SELECT nextval('rc_ids'::regclass)").returncode, 0)

    def test_regclass_storage_rejects_invalid_identity_payloads(self):
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'regclass-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE rc_stored (target regclass)')
            self.ok(server, "INSERT INTO rc_stored VALUES ('pg_type'::regclass)")
            server.kill()
            for case in ['negative', 'overflow', 'wrong-value-kind']:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'regclass-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def corrupt(catalog):
                        rows = catalog.get('tables', {}).get('rc_stored', {}).get('rows', [])
                        if not rows:
                            return
                        rows[0][0] = {'Integer':1247} if case == 'wrong-value-kind' else {'Relation':-1 if case == 'negative' else 4294967296}
                    self.rewrite_catalog_records(root, filename, corrupt)
                    self.fails_startup(root, 'invalid')

    def test_relation_oids_are_durable_and_not_reused_after_abort(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'relation-identity-{checkpoint}')
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE oid_rows (id int)')
                self.ok(server, 'CREATE SEQUENCE oid_ids START 10')
                self.ok(server, 'ALTER SEQUENCE oid_ids OWNED BY oid_rows.id')
                self.ok(server, "ALTER TABLE oid_rows ALTER id SET DEFAULT nextval('oid_ids')")
                self.ok(server, 'INSERT INTO oid_rows DEFAULT VALUES')
                first = self.latest_catalog(root, filename)
                identities = first['relation_oids'].copy()
                self.assertEqual(len(set(identities.values())), len(identities))
                self.assertTrue(all(16384 <= oid <= 4294967295 for oid in identities.values()))
                self.assertNotEqual(identities['oid_ids'], first['sequence_ids']['oid_ids'])
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO oid_rows DEFAULT VALUES')
                self.assertEqual(self.latest_catalog(root, filename)['relation_oids'], identities)
                self.assertEqual(self.ok(server, 'SELECT * FROM oid_rows ORDER BY id'), '10\n11\n')
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, 'DROP TABLE oid_rows')
                    self.sequence_query(sock, 'CREATE TABLE oid_rows (id int)')
                    self.sequence_query(sock, 'CREATE SEQUENCE oid_ids')
                    self.sequence_query(sock, 'ROLLBACK')
                self.assertEqual(self.latest_catalog(root, filename)['relation_oids'], identities)
                self.assertEqual(self.ok(server, 'SELECT * FROM oid_rows ORDER BY id'), '10\n11\n')
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, 'CREATE TABLE aborted_oid (id int)')
                    self.sequence_query(sock, 'CREATE SEQUENCE aborted_seq')
                    reserved = self.latest_catalog(root, filename)
                    self.assertNotIn('aborted_oid', reserved['relation_oids'])
                    self.assertNotIn('aborted_seq', reserved['relation_oids'])
                    self.assertGreaterEqual(reserved['next_relation_oid'], first['next_relation_oid'] + 2)
                    server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertNotEqual(server.query('SELECT * FROM aborted_oid').returncode, 0)
                self.ok(server, 'CREATE TABLE aborted_oid (id int)')
                after_abort = self.latest_catalog(root, filename)
                self.assertGreaterEqual(after_abort['relation_oids']['aborted_oid'], reserved['next_relation_oid'])
                self.ok(server, 'DROP TABLE oid_rows')
                dropped = self.latest_catalog(root, filename)
                self.assertNotIn('oid_rows', dropped['relation_oids'])
                self.assertNotIn('oid_ids', dropped['relation_oids'])
                self.ok(server, 'CREATE TABLE oid_rows (id int)')
                self.ok(server, 'CREATE SEQUENCE oid_ids')
                recreated = self.latest_catalog(root, filename)
                self.assertGreater(recreated['relation_oids']['oid_rows'], identities['oid_rows'])
                self.assertGreater(recreated['relation_oids']['oid_ids'], identities['oid_ids'])
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO oid_rows VALUES (9)')
                self.assertEqual(self.latest_catalog(root, filename)['relation_oids'], recreated['relation_oids'])

    def test_relation_oid_legacy_migration_and_corruption(self):
        # Real pre-registry stores from 917671f9. Stripping only the registry
        # from modern data leaves TOAST and other OIDs in the old namespace.
        archives = {
            1: '2dd1dbe2a187bd961c3d9e583fbd06b71139742a00e673beb06c2134e274f8bb',
            1000: 'fdd253987adafc4d17d5d24929f34721fc3252d9634320aa83b9ed608d2a6d99',
        }
        cases = ['missing-format', 'missing-next', 'missing-map', 'bad-format',
                 'duplicate', 'missing-relation', 'dangling-relation', 'reserved-oid',
                 'beyond-u32', 'low-next', 'invalid-next', 'duplicate-toast']
        for checkpoint, digest in archives.items():
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.path / f'relation-legacy-{checkpoint}'
            base.mkdir(mode=0o700)
            archive = ROOT / 'tests/fixtures/legacy-relations' / f'append-{checkpoint}.tar.gz'
            self.assertEqual(hashlib.sha256(archive.read_bytes()).hexdigest(), digest)
            with tarfile.open(archive, 'r:gz') as store:
                store.extractall(base, filter='data')
            self.file(base, filename).parent.chmod(0o700)
            legacy = self.latest_catalog(base, filename)
            self.assertNotIn('relation_format', legacy)
            self.assertNotIn('options', legacy['tables']['ledger'])
            server = self.start(base, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, 'SELECT * FROM ledger'), '1|seed\n')
            # The migration must be durable even before the next user write.
            migrated = self.latest_catalog(base, filename)
            self.assertEqual(migrated['relation_format'], 1)
            self.assertEqual(set(migrated['relation_oids']), set(migrated['tables']) | set(migrated['sequences']))
            self.assertEqual(migrated['sequence_owners'], legacy['sequence_owners'])
            toast = migrated['tables']['ledger']['options']['toast_oid']
            self.assertNotIn(toast, migrated['relation_oids'].values())
            self.assertLess(toast, migrated['next_relation_oid'])
            server.kill()
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'INSERT INTO identity_owner DEFAULT VALUES')
            self.assertEqual(self.ok(server, 'SELECT * FROM identity_owner ORDER BY id'), '10\n11\n')
            server.kill()
            restored = self.latest_catalog(base, filename)
            self.assertEqual(restored['relation_oids'], migrated['relation_oids'])
            self.assertEqual(restored['tables']['ledger']['options']['toast_oid'], toast)
            self.assertEqual(restored['next_relation_oid'], migrated['next_relation_oid'])
            for case in cases:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'relation-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def corrupt(catalog):
                        if 'identity_owner' not in catalog.get('relation_oids', {}):
                            return
                        mapping = catalog['relation_oids']
                        if case.startswith('missing-') and case != 'missing-relation':
                            field = {'missing-format':'relation_format', 'missing-next':'next_relation_oid', 'missing-map':'relation_oids'}[case]
                            catalog.pop(field)
                        elif case == 'bad-format': catalog['relation_format'] = 99
                        elif case == 'duplicate': mapping['identity_owner'] = mapping['identity_ids']
                        elif case == 'duplicate-toast': mapping['identity_owner'] = toast
                        elif case == 'missing-relation': mapping.pop('identity_owner')
                        elif case == 'dangling-relation': mapping['absent'] = catalog['next_relation_oid'] - 1
                        elif case == 'reserved-oid': mapping['identity_owner'] = 1247
                        elif case == 'beyond-u32': mapping['identity_owner'] = 4294967296
                        elif case == 'low-next': catalog['next_relation_oid'] = mapping['identity_owner']
                        elif case == 'invalid-next': catalog['next_relation_oid'] = 4294967297

                    self.rewrite_catalog_records(root, filename, corrupt)
                    expected = {'beyond-u32': 'invalid value',
                                'duplicate-toast': 'invalid stored relation options'}
                    self.fails_startup(root, expected.get(case, 'relation'))

    def test_relation_oid_exhaustion_preserves_existing_data(self):
        root = self.copy('relation-exhaustion')
        server = self.start(root, checkpoint=1)
        self.ok(server, 'CREATE TABLE final_relation (id int)')
        self.ok(server, 'INSERT INTO final_relation VALUES (7)')
        server.kill()
        def exhaust(catalog):
            catalog['next_relation_oid'] = 4294967295
        self.rewrite_catalog_records(root, 'checkpoint', exhaust)
        server = self.start(root, checkpoint=1)
        self.ok(server, 'CREATE SEQUENCE last_oid')
        latest = self.latest_catalog(root, 'checkpoint')
        self.assertEqual(latest['relation_oids']['last_oid'], 4294967295)
        self.assertEqual(latest['next_relation_oid'], 4294967296)
        for sql in ['CREATE TABLE no_oid (id int)', 'CREATE SEQUENCE no_oid_seq']:
            failed = server.query(sql)
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn('relation OID space exhausted', failed.stderr)
        self.assertEqual(self.ok(server, 'SELECT * FROM final_relation'), '7\n')
        self.ok(server, 'DROP SEQUENCE last_oid')
        self.assertNotEqual(server.query('CREATE SEQUENCE last_oid').returncode, 0)
        server.kill()
        server = self.start(root, checkpoint=1)
        self.assertEqual(self.ok(server, 'SELECT * FROM final_relation'), '7\n')
        self.assertNotEqual(server.query('CREATE TABLE no_oid (id int)').returncode, 0)

    def test_sequence_ownership_corruption_is_rejected(self):
        cases = ['missing-map', 'missing-format', 'bad-format', 'dangling-sequence',
                 'missing-table', 'bad-column', 'null-map']
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'ownership-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE ownership_parent (id int)')
            self.ok(server, 'CREATE SEQUENCE ownership_ids')
            self.ok(server, 'ALTER SEQUENCE ownership_ids OWNED BY ownership_parent.id')
            server.kill()
            for case in cases:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'ownership-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def corrupt(catalog):
                        if not catalog.get('sequence_owners'):
                            return
                        owners = catalog['sequence_owners']
                        identity = next(iter(owners))
                        if case == 'missing-map':
                            catalog.pop('sequence_owners')
                        elif case == 'missing-format':
                            catalog.pop('ownership_format')
                        elif case == 'bad-format':
                            catalog['ownership_format'] = 99
                        elif case == 'dangling-sequence':
                            owners[str(catalog['next_sequence_id'] + 50)] = owners.pop(identity)
                        elif case == 'missing-table':
                            owners[identity]['table'] = 'missing_parent'
                        elif case == 'bad-column':
                            owners[identity]['column'] = 999
                        else:
                            catalog['sequence_owners'] = None

                    self.rewrite_catalog_records(root, filename, corrupt)
                    self.fails_startup(root, 'ownership')

    def test_legacy_sequence_ownership_metadata_migrates(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'ownership-legacy-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE legacy_owner (id int)')
                self.ok(server, 'CREATE SEQUENCE legacy_owned_ids START 17')
                self.assertEqual(self.ok(server, "SELECT nextval('legacy_owned_ids')"), '17\n')
                server.kill()

                def legacy(catalog):
                    catalog.pop('ownership_format', None)
                    catalog.pop('sequence_owners', None)

                self.rewrite_catalog_records(root, 'checkpoint' if checkpoint == 1 else 'wal', legacy)
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('legacy_owned_ids')"), '18\n')
                self.ok(server, 'ALTER SEQUENCE legacy_owned_ids OWNED BY legacy_owner.id')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'DROP TABLE legacy_owner')
                self.assertNotEqual(server.query("SELECT nextval('legacy_owned_ids')").returncode, 0)

    def test_sequence_ownership_recovery_and_transactional_lifecycle(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'ownership-recovery-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE owner_rows (id int)')
                self.ok(server, 'CREATE TABLE other_rows (id int)')
                self.ok(server, 'CREATE SEQUENCE owned_ids START 10')
                self.ok(server, 'ALTER SEQUENCE owned_ids OWNED BY public.owner_rows.id')
                self.ok(server, "ALTER TABLE owner_rows ALTER id SET DEFAULT nextval('owned_ids')")
                self.ok(server, 'INSERT INTO owner_rows DEFAULT VALUES')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO owner_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM owner_rows ORDER BY id'), '10\n11\n')
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, 'ALTER SEQUENCE owned_ids OWNED BY NONE')
                    self.sequence_query(sock, 'DROP TABLE owner_rows')
                    server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, "ALTER TABLE other_rows ALTER id SET DEFAULT nextval('owned_ids')")
                self.assertNotEqual(server.query('DROP TABLE owner_rows').returncode, 0)
                self.ok(server, 'INSERT INTO owner_rows DEFAULT VALUES')
                self.ok(server, 'ALTER TABLE other_rows ALTER id DROP DEFAULT')
                self.ok(server, 'DROP TABLE owner_rows')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertNotEqual(server.query("SELECT nextval('owned_ids')").returncode, 0)
                self.ok(server, 'CREATE SEQUENCE owned_ids START 90')
                self.assertEqual(self.ok(server, "SELECT nextval('owned_ids')"), '90\n')
                self.ok(server, 'ALTER SEQUENCE owned_ids OWNED BY other_rows.id')
                self.ok(server, 'ALTER SEQUENCE owned_ids OWNED BY NONE')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'DROP TABLE other_rows')
                self.assertEqual(self.ok(server, "SELECT nextval('owned_ids')"), '91\n')
                self.ok(server, 'DROP SEQUENCE owned_ids')

    def test_altered_defaults_recover_and_uncommitted_changes_disappear(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'alter-default-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE SEQUENCE altered_ids START 10')
                self.ok(server, 'CREATE TABLE altered_rows (id int, label text)')
                self.ok(server, "ALTER TABLE altered_rows ALTER id SET DEFAULT nextval('altered_ids')")
                self.ok(server, "ALTER TABLE altered_rows ALTER label SET DEFAULT 'stored'")
                self.ok(server, 'INSERT INTO altered_rows DEFAULT VALUES')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO altered_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM altered_rows ORDER BY id'), '10|stored\n11|stored\n')
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, 'ALTER TABLE altered_rows ALTER id DROP DEFAULT')
                    self.sequence_query(sock, "ALTER TABLE altered_rows ALTER label SET DEFAULT 'private'")
                    server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO altered_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM altered_rows ORDER BY id'), '10|stored\n11|stored\n12|stored\n')
                self.assertNotEqual(server.query('DROP SEQUENCE altered_ids').returncode, 0)
                self.ok(server, 'ALTER TABLE altered_rows ALTER id DROP DEFAULT')
                self.ok(server, 'DROP SEQUENCE altered_ids')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO altered_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM altered_rows ORDER BY id'), '10|stored\n11|stored\n12|stored\n|stored\n')

    def test_sequence_defaults_recovery_and_failed_rows_preserve_allocations(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'sequence-default-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE SEQUENCE default_ids START 10')
                self.ok(server, "CREATE TABLE generated_rows (id int DEFAULT nextval('default_ids'), label text NOT NULL)")
                self.ok(server, "INSERT INTO generated_rows (label) VALUES ('committed')")
                failed = server.query("INSERT INTO generated_rows (label) VALUES ('staged'), (NULL)")
                self.assertNotEqual(failed.returncode, 0)
                self.assertIn('violates not-null constraint', failed.stderr)
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT * FROM generated_rows'), '10|committed\n')
                self.ok(server, "INSERT INTO generated_rows (label) VALUES ('recovered')")
                self.assertEqual(self.ok(server, 'SELECT * FROM generated_rows ORDER BY id'), '10|committed\n13|recovered\n')
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, "INSERT INTO generated_rows (label) VALUES ('private')")
                    server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT * FROM generated_rows ORDER BY id'), '10|committed\n13|recovered\n')
                self.ok(server, "INSERT INTO generated_rows (label) VALUES ('after-crash')")
                self.assertEqual(self.ok(server, 'SELECT * FROM generated_rows ORDER BY id'), '10|committed\n13|recovered\n15|after-crash\n')
                blocked = server.query('DROP SEQUENCE default_ids')
                self.assertNotEqual(blocked.returncode, 0)
                self.ok(server, 'DROP TABLE generated_rows')
                self.ok(server, 'DROP SEQUENCE default_ids')
                self.ok(server, 'CREATE SEQUENCE default_ids START 90')
                self.ok(server, "CREATE TABLE generated_rows (id int DEFAULT nextval('default_ids'))")
                self.ok(server, 'INSERT INTO generated_rows DEFAULT VALUES')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO generated_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM generated_rows ORDER BY id'), '90\n91\n')

    def test_sequence_default_dependencies_reject_corrupt_metadata(self):
        cases = ['missing-id', 'missing-source', 'null-id', 'unknown-source',
                 'dangling-id', 'wrong-type', 'non-null-source']
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'default-dependency-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE SEQUENCE dependency_ids')
            self.ok(server, "CREATE TABLE dependency_rows (id int DEFAULT nextval('dependency_ids'))")
            server.kill()
            for case in cases:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'default-dependency-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def corrupt(catalog):
                        if 'dependency_rows' not in catalog['tables']:
                            return
                        default = catalog['tables']['dependency_rows']['defaults']['0']
                        if case == 'missing-id':
                            default.pop('sequence_id')
                        elif case == 'missing-source':
                            default.pop('source')
                        elif case == 'null-id':
                            default['sequence_id'] = None
                        elif case == 'unknown-source':
                            default['source'] = 'other'
                        elif case == 'dangling-id':
                            default['sequence_id'] = catalog['next_sequence_id'] + 50
                        elif case == 'wrong-type':
                            default['ty'] = 'Text'
                        else:
                            default['value'] = {'Integer': 5}

                    self.rewrite_catalog_records(root, filename, corrupt)
                    self.fails_startup(root, 'default')

    def test_sequence_default_allocation_crash_keeps_rows_private(self):
        base = self.copy('sequence-default-fault-base')
        server = self.start(base)
        self.ok(server, 'CREATE SEQUENCE fault_default_ids START 20')
        self.ok(server, "CREATE TABLE fault_default_rows (id int DEFAULT nextval('fault_default_ids'))")
        server.kill()
        for point in ['after_wal_sync', 'after_checkpoint_directory_sync', 'after_publish']:
            with self.subTest(point=point):
                root = self.path / f'default-fault-{point}'
                shutil.copytree(base, root)
                server = self.start(root, binary=FAULTS, fault=point, checkpoint=1)
                with server.client() as sock:
                    sock.sendall(packet(b'Q', b'INSERT INTO fault_default_rows DEFAULT VALUES\0'))
                    server.pause()
                    sock.settimeout(0.1)
                    try:
                        while True:
                            tag, _ = message(sock)
                            self.assertNotIn(tag, [b'D', b'C', b'Z'])
                    except socket.timeout:
                        pass
                    server.kill()
                server = self.start(root)
                self.assertEqual(self.ok(server, 'SELECT * FROM fault_default_rows'), '')
                self.ok(server, 'INSERT INTO fault_default_rows DEFAULT VALUES')
                self.assertEqual(self.ok(server, 'SELECT * FROM fault_default_rows'), '21\n')

    def test_sequence_values_publish_without_uncommitted_tables_or_rows(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'sequence-values-{checkpoint}')
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE SEQUENCE durable_value START 10')
                with server.client() as sock:
                    for sql in ['BEGIN', 'CREATE TABLE hidden_table (n int)',
                                "INSERT INTO ledger VALUES (2, 'uncommitted')"]:
                        self.sequence_query(sock, sql)
                    self.assertEqual(self.sequence_query(sock, "SELECT nextval('durable_value')"), [[b'10']])
                    self.assertEqual(self.sequence_query(sock, "SELECT setval('durable_value', 40, false)"), [[b'40']])
                    server.kill()
                catalog = self.latest_catalog(root, filename)
                self.assertNotIn('hidden_table', catalog['tables'])
                self.assertEqual(len(catalog['tables']['ledger']['rows']), 1)
                identity = catalog['sequence_ids']['durable_value']
                self.assertEqual(catalog['sequence_values'][str(identity)], {'last_value': 40, 'is_called': False})
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger'), '1|seed\n')
                self.ok(server, 'CREATE TABLE hidden_table (n int)')
                self.assertEqual(self.ok(server, "SELECT nextval('durable_value')"), '40\n')
                # A later table commit must not overwrite already published state.
                with server.client() as sock:
                    self.sequence_query(sock, 'BEGIN')
                    self.sequence_query(sock, "INSERT INTO ledger VALUES (3, 'committed')")
                    self.assertEqual(self.sequence_query(sock, "SELECT nextval('durable_value')"), [[b'41']])
                    self.sequence_query(sock, 'COMMIT')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('durable_value')"), '42\n')
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger ORDER BY n'), '1|seed\n3|committed\n')

    def test_sequence_identity_reservations_and_provisional_values(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'sequence-identity-{checkpoint}')
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE SEQUENCE identity_value START 5')
                self.assertEqual(self.ok(server, "SELECT nextval('identity_value')"), '5\n')
                server.kill()
                original = self.latest_catalog(root, filename)
                old_id = original['sequence_ids']['identity_value']
                old_next = original['next_sequence_id']
                server = self.start(root, checkpoint=checkpoint)
                with server.client() as sock:
                    for sql in ['BEGIN', 'DROP SEQUENCE identity_value',
                                'CREATE SEQUENCE identity_value START 90']:
                        self.sequence_query(sock, sql)
                    self.assertEqual(self.sequence_query(sock, "SELECT nextval('identity_value')"), [[b'90']])
                    server.kill()
                reserved = self.latest_catalog(root, filename)
                self.assertEqual(reserved['sequence_ids']['identity_value'], old_id)
                self.assertEqual(reserved['sequence_values'][str(old_id)], {'last_value': 5, 'is_called': True})
                self.assertGreater(reserved['next_sequence_id'], old_next)
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('identity_value')"), '6\n')
                with server.client() as sock:
                    for sql in ['BEGIN', 'DROP SEQUENCE identity_value',
                                'CREATE SEQUENCE identity_value START 90']:
                        self.sequence_query(sock, sql)
                    self.assertEqual(self.sequence_query(sock, "SELECT nextval('identity_value')"), [[b'90']])
                    self.sequence_query(sock, 'COMMIT')
                server.kill()
                committed = self.latest_catalog(root, filename)
                new_id = committed['sequence_ids']['identity_value']
                self.assertGreaterEqual(new_id, reserved['next_sequence_id'])
                self.assertNotIn(str(old_id), committed['sequence_values'])
                self.assertEqual(committed['sequence_values'][str(new_id)], {'last_value': 90, 'is_called': True})
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('identity_value')"), '91\n')

    def test_sequence_definition_only_legacy_migrates_once(self):
        fields = ['sequence_format', 'next_sequence_id', 'sequence_ids', 'sequence_values']
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'sequence-migration-{checkpoint}')
                filename = 'checkpoint' if checkpoint == 1 else 'wal'
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE SEQUENCE legacy_value START 17')
                server.kill()

                def legacy(catalog):
                    for field in fields:
                        catalog.pop(field, None)

                self.rewrite_catalog_records(root, filename, legacy)
                server = self.start(root, checkpoint=checkpoint)
                # Migration is durable before any SQL request.
                server.kill()
                migrated = self.latest_catalog(root, filename)
                self.assertEqual(migrated['sequence_format'], 1)
                identity = migrated['sequence_ids']['legacy_value']
                self.assertEqual(migrated['sequence_values'][str(identity)], {'last_value': 17, 'is_called': False})
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('legacy_value')"), '17\n')
                server.kill()
                server = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(server, "SELECT nextval('legacy_value')"), '18\n')
                self.assertEqual(self.ok(server, 'SELECT n, label FROM ledger'), '1|seed\n')

    def test_sequence_state_corruption_rejected_with_valid_checksum(self):
        cases = ['missing-counter', 'missing-ids-map', 'missing-values-map', 'reused-counter', 'zero-id', 'missing-id', 'missing-state',
                 'out-of-bounds', 'extra-state', 'unknown-format', 'partial-legacy']
        for checkpoint in [1, 1000]:
            filename = 'checkpoint' if checkpoint == 1 else 'wal'
            base = self.copy(f'sequence-state-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE SEQUENCE state_value AS smallint')
            server.kill()
            for case in cases:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'sequence-state-{checkpoint}-{case}'
                    shutil.copytree(base, root)

                    def corrupt(catalog):
                        if 'state_value' not in catalog.get('sequence_ids', {}):
                            return
                        identity = catalog['sequence_ids']['state_value']
                        if case == 'missing-counter':
                            catalog.pop('next_sequence_id')
                        elif case == 'missing-ids-map':
                            catalog.pop('sequence_ids')
                        elif case == 'missing-values-map':
                            catalog.pop('sequence_values')
                        elif case == 'reused-counter':
                            catalog['next_sequence_id'] = identity
                        elif case == 'zero-id':
                            catalog['sequence_ids']['state_value'] = 0
                        elif case == 'missing-id':
                            catalog['sequence_ids'].pop('state_value')
                        elif case == 'missing-state':
                            catalog['sequence_values'].pop(str(identity))
                        elif case == 'out-of-bounds':
                            catalog['sequence_values'][str(identity)]['last_value'] = 32768
                        elif case == 'extra-state':
                            catalog['sequence_values'][str(identity + 1)] = {'last_value': 1, 'is_called': False}
                        elif case == 'unknown-format':
                            catalog['sequence_format'] = 99
                        else:
                            catalog.pop('sequence_format')

                    self.rewrite_catalog_records(root, filename, corrupt)
                    error = 'invalid stored sequence format' if case in ['unknown-format', 'partial-legacy'] else 'invalid stored sequence state'
                    self.fails_startup(root, error)

    def test_sequence_allocation_durable_before_result_and_poison_on_failure(self):
        base = self.copy('sequence-fault-base')
        server = self.start(base)
        self.ok(server, 'CREATE SEQUENCE fault_value START 10')
        server.kill()
        for point in ['before_wal_write', 'after_wal_header', 'after_wal_sync',
                      'after_checkpoint_sync', 'after_checkpoint_rename',
                      'after_checkpoint_directory_sync', 'after_wal_truncate', 'after_publish']:
            with self.subTest(point=point):
                root = self.path / f'sequence-fault-{point}'
                shutil.copytree(base, root)
                server = self.start(root, binary=FAULTS, fault=point, checkpoint=1)
                with server.client() as sock:
                    sock.sendall(packet(b'Q', b"SELECT nextval('fault_value')\0"))
                    server.pause()
                    # RowDescription may precede execution; no value or success may.
                    sock.settimeout(0.1)
                    try:
                        while True:
                            tag, _ = message(sock)
                            self.assertNotIn(tag, [b'D', b'C', b'Z'])
                    except socket.timeout:
                        pass
                    server.kill()
                server = self.start(root)
                expected = '10\n' if point in ['before_wal_write', 'after_wal_header'] else '11\n'
                self.assertEqual(self.ok(server, "SELECT nextval('fault_value')"), expected)
                server.kill()
        for fault in ['short_write', 'disk_full', 'sync_failure']:
            with self.subTest(fault=fault):
                root = self.path / f'sequence-io-{fault}'
                shutil.copytree(base, root)
                server = self.start(root, binary=FAULTS, fault=fault)
                with server.client() as sock:
                    for sql in ["SELECT nextval('fault_value')", "SELECT nextval('fault_value')", 'COMMIT']:
                        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                        messages = until_ready(sock)
                        self.assertTrue(any(tag == b'E' and b'C58030\0' in body for tag, body in messages), messages)
                        self.assertFalse(any(tag in [b'D', b'C'] for tag, _ in messages), messages)

    def test_column_defaults_and_deferred_coercion_survive_recovery(self):
        select = 'SELECT id, label, items, document, flag, stamp, score FROM default_values ORDER BY id'
        suffix = '|{1,NULL}|{"a": 2, "bb": 1}|f|2026-12-07 12:34:56.13|-0.5\n'
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'default-recovery-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, "CREATE TABLE default_values (id int DEFAULT 7 NOT NULL, label varchar(2) DEFAULT 'long'::varchar(2), items int[] DEFAULT '{1,NULL}'::int[], document jsonb DEFAULT '{\"bb\":1,\"a\":2}'::jsonb, flag bool DEFAULT false, stamp timestamp(2) DEFAULT '2026-12-07 12:34:56.129'::timestamp, score float8 DEFAULT '-0.5'::float8)")
                self.ok(server, "CREATE TABLE default_bad (id int, word varchar(2) DEFAULT 'long', words varchar(2)[] DEFAULT '{long}')")
                self.ok(server, 'CREATE TABLE default_null (id int NOT NULL DEFAULT NULL)')
                self.ok(server, 'CREATE TABLE default_overflow (id int DEFAULT 2147483648::int)')
                self.ok(server, "CREATE TABLE default_stable (id int, stamp timestamp DEFAULT ''::text::timestamp)")
                server.kill()

                restored = self.start(root, checkpoint=checkpoint)
                self.ok(restored, 'INSERT INTO default_values DEFAULT VALUES')
                self.ok(restored, 'INSERT INTO default_values (id, label) VALUES (8, NULL)')
                self.assertEqual(self.ok(restored, select), '7|lo' + suffix + '8|' + suffix)
                self.ok(restored, 'INSERT INTO default_bad VALUES (1, NULL, NULL)')
                for sql, code in [('INSERT INTO default_bad DEFAULT VALUES', b'C22001\0'),
                                  ('INSERT INTO default_bad (id, word) VALUES (2, NULL)', b'C22001\0'),
                                  ('INSERT INTO default_null DEFAULT VALUES', b'C23502\0'),
                                  ('INSERT INTO default_overflow DEFAULT VALUES', b'C22003\0'),
                                  ('INSERT INTO default_stable DEFAULT VALUES', b'C22007\0')]:
                    with restored.client() as sock:
                        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                        messages = until_ready(sock)
                        self.assertTrue(any(tag == b'E' and code in body for tag, body in messages), messages)
                        self.assertFalse(any(tag == b'C' for tag, _ in messages), messages)
                self.assertEqual(self.ok(restored, 'SELECT * FROM default_bad'), '1||\n')
                self.ok(restored, 'INSERT INTO default_null VALUES (1)')
                self.ok(restored, 'INSERT INTO default_overflow VALUES (1), (NULL)')
                self.ok(restored, 'INSERT INTO default_stable VALUES (1, NULL)')
                restored.kill()

                again = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(again, 'SELECT id FROM default_overflow ORDER BY id'), '1\n\n')
                self.assertEqual(self.ok(again, 'SELECT id, stamp IS NULL FROM default_stable'), '1|t\n')
                self.assertEqual(self.ok(again, select), '7|lo' + suffix + '8|' + suffix)
                with again.client() as sock:
                    sock.sendall(parse('INSERT INTO default_values (id) VALUES ($1)', [23])
                                 + bind([struct.pack('!i', 9)], [1]) + execute() + packet(b'S'))
                    messages = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                self.assertEqual(self.ok(again, select), '7|lo' + suffix + '8|' + suffix + '9|lo' + suffix)

    def test_default_catalog_corruption_rejected_with_valid_checksum(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            base = self.copy(f'default-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, "CREATE TABLE default_metadata (id int DEFAULT 7, label varchar(2) DEFAULT 'long')")
            self.ok(server, "INSERT INTO default_metadata VALUES (1, 'ok')")
            server.kill()
            for corruption in ['index', 'value-type', 'integer-range', 'literal-type', 'step', 'final-target', 'regclass-source', 'regclass-step']:
                with self.subTest(checkpoint=checkpoint, corruption=corruption):
                    root = self.path / f'default-corrupt-{checkpoint}-{corruption}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        table = catalog['tables'].get('default_metadata')
                        if table and table['rows']:
                            defaults = table['defaults']
                            self.assertEqual(set(defaults), {'0', '1'})
                            if corruption == 'index':
                                defaults['2'] = defaults['0']
                            elif corruption == 'value-type':
                                defaults['0']['value'] = {'Text': 'wrong'}
                            elif corruption == 'integer-range':
                                defaults['0']['value'] = {'Integer': 2147483648}
                            elif corruption == 'literal-type':
                                defaults['0']['ty'] = 'Text'
                            elif corruption == 'step':
                                defaults['1']['steps'].append('Minus')
                            elif corruption == 'regclass-source':
                                defaults['0']['ty'] = 'Regclass'
                                defaults['0']['value'] = {'Relation': 1247}
                                defaults['0']['steps'] = [{'Cast': {'target': 'Int4', 'explicit': True}}]
                            elif corruption == 'regclass-step':
                                defaults['0']['steps'] = [
                                    {'Cast': {'target': 'Regclass', 'explicit': True}},
                                    {'Cast': {'target': 'Int4', 'explicit': True}},
                                ]
                            else:
                                defaults['0']['steps'].append({'Cast': {'target': 'Text', 'explicit': True}})

                    self.rewrite_catalog_records(root, filename, mutate)
                    error = 'invalid stored table shape' if corruption == 'index' else 'invalid stored column default'
                    self.fails_startup(root, error)

    def test_legacy_catalog_without_defaults_preserves_implicit_nulls(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'default-legacy-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO ledger VALUES (2, NULL)')
                server.kill()

                def mutate(catalog):
                    for table in catalog['tables'].values():
                        table.pop('defaults', None)

                self.rewrite_catalog_records(root, filename, mutate)
                restored = self.start(root, checkpoint=checkpoint)
                self.ok(restored, 'INSERT INTO ledger (n) VALUES (3)')
                self.ok(restored, 'INSERT INTO ledger DEFAULT VALUES')
                select = 'SELECT n, label IS NULL FROM ledger ORDER BY n'
                expected = '1|f\n2|t\n3|t\n|t\n'
                self.assertEqual(self.ok(restored, select), expected)
                restored.kill()
                again = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(again, select), expected)

    def test_named_not_null_metadata_and_enforcement_survive_recovery(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            root = self.copy(f'named-not-null-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE nn_names (a int CONSTRAINT "Required ID" NOT NULL DEFAULT 7, b text NOT NULL DEFAULT \'ok\', optional text)')
            self.ok(server, 'INSERT INTO nn_names DEFAULT VALUES')
            names = {'0': 'Required ID', '1': 'nn_names_b_not_null'}
            server.kill()
            stored = self.latest_catalog(root, filename)['tables']['nn_names']
            self.assertEqual(stored['not_null_names'], names)
            self.assertEqual(stored['not_null_format'], 1)
            server = self.start(root, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, 'SELECT a, b FROM nn_names'), '7|ok\n')
            with server.client() as sock:
                sock.sendall(parse('INSERT INTO nn_names (a, b) VALUES ($1, $2)', [23, 25])
                             + bind([b'8', None]) + execute() + packet(b'S'))
                messages = until_ready(sock)
                self.assertTrue(any(tag == b'E' and b'C23502\0' in body for tag, body in messages), messages)
            self.assertNotEqual(server.query("INSERT INTO nn_names VALUES (8, 'staged', NULL), (9, NULL, NULL)").returncode, 0)
            self.assertEqual(self.ok(server, 'SELECT a, b FROM nn_names'), '7|ok\n')
            self.ok(server, 'ALTER TABLE nn_names ALTER a SET DEFAULT 10')
            self.ok(server, 'INSERT INTO nn_names DEFAULT VALUES')
            client = server.client()
            self.addCleanup(client.close)
            for sql in ['BEGIN', 'DROP TABLE nn_names', 'CREATE TABLE nn_names (a int CONSTRAINT replacement NOT NULL)']:
                self.sequence_query(client, sql)
            server.kill()
            stored = self.latest_catalog(root, filename)['tables']['nn_names']
            self.assertEqual(stored['not_null_names'], names)
            server = self.start(root, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, 'SELECT a, b FROM nn_names ORDER BY a'), '7|ok\n10|ok\n')
            self.assertNotEqual(server.query('INSERT INTO nn_names VALUES (NULL, NULL, NULL)').returncode, 0)

    def test_named_not_null_generated_names_persist_without_collisions(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            root = self.copy(f'named-not-null-generation-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE nn_reserved (a int CONSTRAINT nn_global_a_not_null NOT NULL)')
            self.ok(server, 'CREATE TABLE nn_global (a int NOT NULL)')
            self.ok(server, 'CREATE TABLE nn_reverse (a int CONSTRAINT nn_reverse_b_not_null NOT NULL, b int NOT NULL)')
            table, column = 'nn_' + 't' * 60, 'c' * 63
            self.ok(server, f'CREATE TABLE {table} ({column} int NOT NULL)')
            server.kill()
            expected = {
                'nn_reserved': {'0': 'nn_global_a_not_null'},
                'nn_global': {'0': 'nn_global_a_not_null1'},
                'nn_reverse': {'0': 'nn_reverse_b_not_null', '1': 'nn_reverse_b_not_null1'},
                table: {'0': 'nn_' + 't' * 24 + '_' + 'c' * 26 + '_not_null'},
            }
            for name, names in expected.items():
                self.assertEqual(self.latest_catalog(root, filename)['tables'][name]['not_null_names'], names)
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'DROP TABLE nn_global')
            self.ok(server, 'CREATE TABLE nn_global (a int NOT NULL)')
            server.kill()
            self.assertEqual(self.latest_catalog(root, filename)['tables']['nn_global']['not_null_names'], expected['nn_global'])

    def test_named_not_null_legacy_migration_and_corruption(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            base = self.copy(f'named-not-null-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE nn_metadata (a int NOT NULL, b text CONSTRAINT original_name NOT NULL, c text)')
            self.ok(server, "INSERT INTO nn_metadata VALUES (1, 'seed', NULL)")
            server.kill()
            cases = ['missing-format', 'missing-names', 'version', 'missing-index', 'nullable-index',
                     'out-of-range', 'duplicate', 'empty', 'nul', 'long', 'orphaned-oids']
            for case in cases:
                with self.subTest(checkpoint=checkpoint, case=case):
                    root = self.path / f'named-not-null-corrupt-{checkpoint}-{case}'
                    shutil.copytree(base, root)
                    def corrupt(catalog):
                        table = catalog['tables'].get('nn_metadata')
                        if not table:
                            return
                        names = table['not_null_names']
                        if case == 'orphaned-oids':
                            table.pop('not_null_format')
                            table.pop('not_null_names')
                        elif case == 'missing-format':
                            table.pop('not_null_format')
                        elif case == 'missing-names':
                            table.pop('not_null_names')
                        elif case == 'version':
                            table['not_null_format'] = 2
                        elif case == 'missing-index':
                            names.pop('0')
                        elif case in ['nullable-index', 'out-of-range']:
                            names['2' if case == 'nullable-index' else '99'] = 'extra'
                        elif case == 'duplicate':
                            names['1'] = names['0']
                        else:
                            names['0'] = {'empty': '', 'nul': 'bad\0name', 'long': 'x' * 64}[case]
                    self.rewrite_catalog_records(root, filename, corrupt)
                    error = ('invalid stored constraint identities' if case == 'orphaned-oids'
                             else 'invalid stored NOT NULL')
                    self.fails_startup(root, error)

            # Legacy tables stored required column numbers only. Name-keyed
            # constraint identities were introduced after NOT NULL names.
            def legacy(catalog):
                for table in catalog['tables'].values():
                    table.pop('not_null_format', None)
                    table.pop('not_null_names', None)
                    table.pop('constraint_oids', None)
            self.rewrite_catalog_records(base, filename, legacy)
            server = self.start(base, checkpoint=checkpoint)
            failed = server.query('INSERT INTO nn_metadata VALUES (2, NULL, NULL)')
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn('null value in column "b" of relation "nn_metadata" violates not-null constraint', failed.stderr)
            server.kill()
            names = {'0': 'nn_metadata_a_not_null', '1': 'nn_metadata_b_not_null'}
            stored = self.latest_catalog(base, filename)['tables']['nn_metadata']
            self.assertEqual(stored['not_null_names'], names)
            self.assertEqual(stored['not_null_format'], 1)
            ids = stored['constraint_oids']
            self.assertEqual(set(ids), set(names.values()))
            self.assertEqual(len({identity['oid'] for identity in ids.values()}), 2)
            server = self.start(base, checkpoint=checkpoint)
            self.assertEqual(self.ok(server, 'SELECT a, b FROM nn_metadata'), '1|seed\n')
            query = "SELECT conname, oid FROM pg_constraint WHERE conrelid='nn_metadata'::regclass ORDER BY 1"
            self.assertEqual(self.ok(server, query), ''.join(
                f"{name}|{ids[name]['oid']}\n" for name in sorted(ids)))

    def test_not_null_constraints_and_failed_inserts_survive_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'not-null-recovery-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE required_values (id int NOT NULL, label text NOT NULL, optional text)')
                self.ok(server, "INSERT INTO required_values VALUES (1, 'seed', NULL)")
                with server.client() as sock:
                    sql = "INSERT INTO required_values VALUES (2, 'first', NULL), (3, NULL, 'x')"
                    sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                    messages = until_ready(sock)
                    errors = [body for tag, body in messages if tag == b'E']
                    self.assertEqual(len(errors), 1, messages)
                    self.assertIn(b'C23502\0', errors[0])
                    self.assertFalse(any(tag == b'C' for tag, _ in messages), messages)
                    self.assertEqual(messages[-1], (b'Z', b'I'))
                select = 'SELECT id, label, optional IS NULL FROM required_values ORDER BY id'
                self.assertEqual(self.ok(server, select), '1|seed|t\n')
                server.kill()
                restored = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(restored, select), '1|seed|t\n')
                for sql in ["INSERT INTO required_values VALUES (NULL, 'missing id', NULL)",
                            'INSERT INTO required_values (id) VALUES (4)']:
                    with restored.client() as sock:
                        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                        messages = until_ready(sock)
                        self.assertTrue(any(tag == b'E' and b'C23502\0' in body
                                            for tag, body in messages), messages)
                self.ok(restored, "INSERT INTO required_values VALUES (5, 'after recovery', NULL)")
                restored.kill()
                again = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(again, select), '1|seed|t\n5|after recovery|t\n')

    def test_not_null_catalog_corruption_rejected_with_valid_checksum(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            base = self.copy(f'not-null-corrupt-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE required_values (id int NOT NULL, label text NOT NULL)')
            self.ok(server, "INSERT INTO required_values VALUES (1, 'seed')")
            server.kill()
            for corruption, error in [('index', 'invalid stored table shape'),
                                      ('null', 'stored row violates NOT NULL constraint')]:
                with self.subTest(checkpoint=checkpoint, corruption=corruption):
                    root = self.path / f'not-null-corrupt-{checkpoint}-{corruption}'
                    shutil.copytree(base, root)

                    def mutate(catalog):
                        table = catalog['tables'].get('required_values')
                        if table and table['rows']:
                            self.assertEqual(table['not_null'], [0, 1])
                            if corruption == 'index':
                                table['not_null'].append(2)
                            else:
                                table['rows'][0][1] = 'Null'

                    self.rewrite_catalog_records(root, filename, mutate)
                    self.fails_startup(root, error)

    def test_legacy_catalog_without_not_null_fields_remains_nullable(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'not-null-legacy-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'INSERT INTO ledger VALUES (2, NULL)')
                server.kill()

                def mutate(catalog):
                    for table in catalog['tables'].values():
                        table.pop('not_null', None)
                        table.pop('not_null_format', None)
                        table.pop('not_null_names', None)

                self.rewrite_catalog_records(root, filename, mutate)
                restored = self.start(root, checkpoint=checkpoint)
                select = 'SELECT n, label IS NULL FROM ledger ORDER BY n'
                self.assertEqual(self.ok(restored, select), '1|f\n2|t\n')
                self.ok(restored, 'INSERT INTO ledger VALUES (3, NULL)')
                restored.kill()
                again = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(again, select), '1|f\n2|t\n3|t\n')

    def test_acknowledged_commit_and_uncommitted_ddl_recovery(self):
        root = self.copy('acknowledged')
        server = self.start(root)
        with server.client() as sock:
            for sql in ['BEGIN', 'CREATE TABLE committed (n int)', 'INSERT INTO committed VALUES (7)', 'COMMIT',
                        'BEGIN', 'DROP TABLE ledger', 'CREATE TABLE uncommitted (n int)']:
                sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                messages = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
            server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT n FROM committed'), '7\n')
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger'), '1|seed\n')
        self.assertNotEqual(restored.query('SELECT * FROM uncommitted').returncode, 0)

    def test_coalesce_computed_values_survive_restart(self):
        root = self.copy('coalesce')
        server = self.start(root)
        self.ok(server, "INSERT INTO ledger VALUES (COALESCE(NULL, 2), COALESCE(NULL, 'persisted'))")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'), '1|seed\n2|persisted\n')

    def test_copy_acknowledgement_and_incomplete_input_recovery(self):
        for checkpoint in [1, 1000]:
            root = self.copy(f'copy-input-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE copy_recovery (n int, label text)')
            with server.client() as sock:
                sock.sendall(packet(b'Q', b'COPY public.copy_recovery FROM STDIN\0'))
                self.assertEqual(message(sock)[0], b'G')
                sock.sendall(packet(b'd', b'1\tcommitted\n') + packet(b'c', b''))
                self.assertIn((b'C', b'COPY 1\0'), until_ready(sock))
                sock.sendall(packet(b'Q', b'COPY copy_recovery FROM STDIN\0'))
                self.assertEqual(message(sock)[0], b'G')
                sock.sendall(packet(b'd', b'2\tunfinished\n'))
                server.kill()
            restored = self.start(root)
            self.assertEqual(self.ok(restored, 'SELECT * FROM public.copy_recovery'), '1|committed\n')

    def test_copy_disconnect_and_explicit_rollback_publish_nothing(self):
        root = self.copy('copy-disconnect')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE copy_disconnected (n int)')
        with server.client() as sock:
            sock.sendall(packet(b'Q', b'COPY copy_disconnected FROM STDIN\0'))
            self.assertEqual(message(sock)[0], b'G')
            sock.sendall(packet(b'd', b'1\n'))
        self.assertEqual(self.ok(server, 'SELECT * FROM copy_disconnected'), '')
        with server.client() as sock:
            sock.sendall(packet(b'Q', b'BEGIN\0'))
            until_ready(sock)
            sock.sendall(packet(b'Q', b'COPY copy_disconnected FROM STDIN\0'))
            self.assertEqual(message(sock)[0], b'G')
            sock.sendall(packet(b'd', b'2\n') + packet(b'c', b''))
            result = until_ready(sock)
            self.assertIn((b'C', b'COPY 1\0'), result)
            self.assertEqual(result[-1], (b'Z', b'T'))
            server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM copy_disconnected'), '')

    def test_copy_storage_failure_never_acknowledges_success(self):
        root = self.copy('copy-sync-failure')
        server = self.start(root, binary=FAULTS, fault='sync_failure')
        with server.client() as sock:
            sock.sendall(packet(b'Q', b'COPY ledger FROM STDIN\0'))
            self.assertEqual(message(sock)[0], b'G')
            sock.sendall(packet(b'd', b'2\tuncertain\n') + packet(b'c', b''))
            result = until_ready(sock)
            self.assertTrue(any(tag == b'E' and b'C58030\0' in data for tag, data in result), result)
            self.assertFalse(any(tag == b'C' for tag, _ in result), result)
        self.assertNotEqual(server.query('SELECT * FROM ledger').returncode, 0)

    def test_unsigned_oid_values_survive_restart(self):
        root = self.copy('oid-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE object_ids (id oid)')
        self.ok(server, "INSERT INTO object_ids VALUES (0), (2147483648), ('4294967295'), (NULL)")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT id FROM object_ids ORDER BY id'),
                         '0\n2147483648\n4294967295\n\n')
        self.assertEqual(self.ok(restored, "SELECT id::int, id::bigint FROM object_ids WHERE id = '4294967295'"),
                         '-1|4294967295\n')

    def test_smallint_values_survive_restart(self):
        root = self.copy('smallint-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE small_values (n smallint)')
        self.ok(server, 'INSERT INTO small_values VALUES (-32768), (32767), (NULL)')
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT n, n::int, n::bigint FROM small_values ORDER BY small_values.n'),
                         '-32768|-32768|-32768\n32767|32767|32767\n||\n')

    def test_timestamp_precision_infinities_and_rounded_endpoint_survive_restart(self):
        root = self.copy('timestamp-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE instants (n int, occurred timestamp(3))')
        self.ok(server, """INSERT INTO instants VALUES
            (1, '2000-01-01 00:00:00.123456'),
            (2, '1999-12-31 23:59:59.9994'),
            (3, 'infinity'), (4, '-infinity'), (5, NULL),
            (6, '294276-12-31 23:59:59.999999')""")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT n, occurred FROM instants ORDER BY n'),
                         '1|2000-01-01 00:00:00.123\n'
                         '2|1999-12-31 23:59:59.999\n'
                         '3|infinity\n4|-infinity\n5|\n6|294277-01-01 00:00:00\n')

    def test_timestamptz_instants_render_in_session_zone_after_recovery(self):
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'timestamptz-values-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE zoned_instants (id int, occurred timestamptz(3))')
                self.ok(server, """INSERT INTO zoned_instants VALUES
                    (1,'2000-01-01 04:00:00.123456-08'),
                    (2,'2026-03-08 02:30:00 America/Los_Angeles'),
                    (3,'2026-11-01 01:30:00 America/Los_Angeles'),
                    (4,'infinity'),(5,'-infinity'),(6,NULL),(7,'4713-01-01 BC'),
                    (8,'4714-11-23 16:00:00-08 BC')""")
                server.kill()
                restored = self.start(root, checkpoint=checkpoint)
                self.assertEqual(self.ok(restored, 'SELECT id, occurred FROM zoned_instants ORDER BY id'),
                                 '1|2000-01-01 12:00:00.123+00\n'
                                 '2|2026-03-08 10:30:00+00\n'
                                 '3|2026-11-01 09:30:00+00\n'
                                 '4|infinity\n5|-infinity\n6|\n'
                                 '7|4713-01-01 00:00:00+00 BC\n'
                                 '8|4714-11-24 00:00:00+00 BC\n')
                with restored.client() as sock:
                    sock.sendall(packet(b'Q', b"SET TimeZone='America/Los_Angeles'\0"))
                    messages = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                    sock.sendall(packet(b'Q', b'SELECT occurred FROM zoned_instants ORDER BY id\0'))
                    messages = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                    self.assertEqual([row_values(body)[0] for tag, body in messages if tag == b'D'],
                                     [b'2000-01-01 04:00:00.123-08',
                                      b'2026-03-08 03:30:00-07',
                                      b'2026-11-01 01:30:00-08',
                                      b'infinity', b'-infinity', None,
                                      b'4714-12-31 16:07:02-07:52:58 BC',
                                      b'4714-11-23 16:07:02-07:52:58 BC'])
                    sock.sendall(packet(b'Q', b"SET TimeZone='UTC'\0"))
                    messages = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                    sock.sendall(packet(b'Q', b'SELECT occurred FROM zoned_instants WHERE id=1\0'))
                    messages = until_ready(sock)
                    self.assertEqual([row_values(body)[0] for tag, body in messages if tag == b'D'],
                                     [b'2000-01-01 12:00:00.123+00'])
                restored.kill()

    def test_timestamptz_corrupt_values_rejected_before_serving(self):
        for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
            base = self.copy(f'timestamptz-corruption-base-{checkpoint}')
            server = self.start(base, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE zoned_instants (occurred timestamptz(0))')
            self.ok(server, "INSERT INTO zoned_instants VALUES ('2000-01-01 00:00:00Z')")
            server.kill()
            for label, precision, value, error in [
                ('below-bound', 0, -211_813_488_001_000_000, 'stored value does not match column type'),
                ('above-bound', 0, 9_223_371_331_200_000_000, 'stored value does not match column type'),
                ('rounding', 0, 1, 'stored value does not match column type'),
                ('precision', 7, None, 'invalid stored column'),
            ]:
                with self.subTest(checkpoint=checkpoint, label=label):
                    root = self.path / f'timestamptz-corrupt-{checkpoint}-{label}'
                    shutil.copytree(base, root)
                    def corrupt(catalog):
                        table = catalog['tables'].get('zoned_instants')
                        if table is not None:
                            table['columns'][0]['ty'] = {'Timestamptz': precision}
                            table['rows'] = [] if value is None else [[{'Timestamptz': value}]]
                    self.rewrite_catalog_records(root, filename, corrupt)
                    self.fails_startup(root, error)

    def test_float8_ieee_bits_survive_wal_and_checkpoint_recovery(self):
        bits = [0, 0x8000000000000000, 1, 0x7fefffffffffffff,
                0x7ff0000000000000, 0xfff0000000000000,
                0x7ff8000000000001, 0xfff8000000000042, 0x7ff0000000000001]
        for checkpoint in [1, 1000]:
            with self.subTest(checkpoint=checkpoint):
                root = self.copy(f'float8-bits-{checkpoint}')
                server = self.start(root, checkpoint=checkpoint)
                self.ok(server, 'CREATE TABLE measurements (n int, value float8)')
                with server.client() as sock:
                    for number, value in enumerate(bits):
                        sock.sendall(parse('INSERT INTO measurements VALUES ($1, $2)', [23, 701])
                                     + bind([struct.pack('!i', number), struct.pack('!Q', value)], [1])
                                     + execute() + packet(b'S'))
                        messages = until_ready(sock)
                        self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                server.kill()
                restored = self.start(root)
                with restored.client() as sock:
                    sock.sendall(parse('SELECT value FROM measurements ORDER BY n')
                                 + bind(results=[1]) + execute() + packet(b'S'))
                    messages = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in messages), messages)
                    self.assertEqual([row_values(body)[0] for tag, body in messages if tag == b'D'],
                                     [struct.pack('!Q', value) for value in bits])
                restored.kill()

    def test_bytea_preserves_every_byte_null_and_empty_after_recovery(self):
        values = [bytes(range(256)), b'', None, b'\x00\xff\x5c']
        for checkpoint in [1, 1000]:
            root = self.copy(f'bytea-values-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE binary_values (n int, data bytea)')
            with server.client() as sock:
                for number, value in enumerate(values):
                    sock.sendall(parse('INSERT INTO binary_values VALUES ($1, $2)', [23, 17])
                                 + bind([struct.pack('!i', number), value], [1])
                                 + execute() + packet(b'S'))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse('SELECT data FROM binary_values ORDER BY n')
                             + bind(results=[1]) + execute() + packet(b'S'))
                result = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b'D'], values)
            restored.kill()

    def test_inet_preserves_addresses_and_masks_after_recovery(self):
        values = [bytes.fromhex("022000047f000001"), bytes.fromhex("020800040affffff"),
                  bytes.fromhex("03800010") + bytes(15) + b"\x01",
                  bytes.fromhex("0340001020010db8") + bytes(11) + b"\x01", None]
        for checkpoint in [1, 1000]:
            root = self.copy(f"inet-values-{checkpoint}")
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, "CREATE TABLE addresses (n int, ip inet)")
            with server.client() as sock:
                for number, raw in enumerate(values):
                    sock.sendall(parse("INSERT INTO addresses VALUES ($1, $2)", [23, 869])
                                 + bind([struct.pack("!i", number), raw], [1]) + execute() + packet(b"S"))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b"E" for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse("SELECT ip FROM addresses ORDER BY n") + bind(results=[1]) + execute() + packet(b"S"))
                result = until_ready(sock)
                self.assertFalse(any(tag == b"E" for tag, _ in result), result)
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b"D"], values)
            restored.kill()

    def test_dates_preserve_full_range_and_infinities_after_recovery(self):
        values = [-2147483648, -2451545, -10957, -1, 0, 2145031948, 2147483647, None]
        for checkpoint in [1, 1000]:
            root = self.copy(f'date-values-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE dates (n int, day date)')
            with server.client() as sock:
                for number, value in enumerate(values):
                    raw = None if value is None else struct.pack('!i', value)
                    sock.sendall(parse('INSERT INTO dates VALUES ($1, $2)', [23, 1082])
                                 + bind([struct.pack('!i', number), raw], [1]) + execute() + packet(b'S'))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse('SELECT day FROM dates ORDER BY n') + bind(results=[1]) + execute() + packet(b'S'))
                result = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b'D'],
                                 [None if value is None else struct.pack('!i', value) for value in values])
            restored.kill()

    def test_inet_catalog_corruption_rejected_with_valid_checksum(self):
        base = self.copy("inet-corruption-base")
        server = self.start(base)
        self.ok(server, "CREATE TABLE addresses (ip inet)")
        self.ok(server, "INSERT INTO addresses VALUES ('127.0.0.1')")
        server.kill()
        for label, family, bits, address in [
            ("family", 4, 32, [0] * 16), ("v4-mask", 2, 33, [0] * 16),
            ("v6-mask", 3, 129, [0] * 16), ("v4-padding", 2, 32, [0] * 15 + [1]),
        ]:
            with self.subTest(label=label):
                root = self.path / f"inet-corrupt-{label}"
                shutil.copytree(base, root)
                wal = self.file(root, "wal")
                data = wal.read_bytes()
                offset = 40
                while offset < len(data):
                    last = offset
                    length = struct.unpack("!Q", data[offset + 16:offset + 24])[0]
                    offset += 56 + length
                catalog = self.latest_catalog(root, "wal")
                catalog["tables"]["addresses"]["rows"] = [[{"Inet": {"family": family, "bits": bits, "address": address}}]]
                payload = json.dumps(catalog).encode()
                fields = data[last + 8:last + 16] + struct.pack("!Q", len(payload))
                record = b"SQREC001" + fields + hashlib.sha256(fields + payload).digest() + payload
                wal.write_bytes(data[:last] + record)
                self.fails_startup(root, "stored value does not match column type")

    def test_json_preserves_original_text_after_recovery(self):
        values = [b' {"a":1,"a":2} ', b'1e99999999', b'"\\u0000"', b'"\\ud800"', b'null', None]
        for checkpoint in [1, 1000]:
            root = self.copy(f'json-values-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE json_values (n int, document json)')
            with server.client() as sock:
                for number, value in enumerate(values):
                    raw = value
                    sock.sendall(parse('INSERT INTO json_values VALUES ($1, $2)', [23, 114])
                                 + bind([struct.pack('!i', number), raw], [1]) + execute() + packet(b'S'))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse('SELECT document FROM json_values ORDER BY n') + bind(results=[1]) + execute() + packet(b'S'))
                result = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b'D'],
                                 values)
            restored.kill()

    def test_jsonb_canonical_values_deep_and_expanded_documents_survive_recovery(self):
        deep = b'[' * 128 + b'0' + b']' * 128
        expanded_input = b'[' + b','.join([b'1e131071'] * 9) + b']'
        expanded_output = b'[' + b', '.join([b'1' + b'0' * 131071] * 9) + b']'
        self.assertGreater(len(expanded_output), 1024 * 1024)
        values = [(b'{"bb":1,"a":2,"bb":3}', b'{"a": 2, "bb": 3}'),
                  (b'1.2300e2', b'123.00'), (b'-0.00', b'0.00'), (b'null', b'null'),
                  (deep, deep), (expanded_input, expanded_output), (None, None)]

        def expanded_response(sock):
            # This case deliberately exceeds the ordinary test helper's 1 MiB
            # response cap through legal numeric expansion, not a large request.
            messages = []
            for _ in range(256):
                tag = exact(sock, 1)
                size = struct.unpack('!I', exact(sock, 4))[0]
                self.assertTrue(4 <= size <= 32 * 1024 * 1024, size)
                messages.append((tag, exact(sock, size - 4)))
                if tag == b'Z':
                    return messages
            self.fail('JSONB recovery response did not reach ReadyForQuery')

        for checkpoint in [1, 1000]:
            root = self.copy(f'jsonb-values-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE jsonb_values (n int, document jsonb)')
            with server.client() as sock:
                for number, (raw, _) in enumerate(values):
                    parameter = None if raw is None else b'\x01' + raw
                    sock.sendall(parse('INSERT INTO jsonb_values VALUES ($1, $2)', [23, 3802])
                                 + bind([struct.pack('!i', number), parameter], [1])
                                 + execute() + packet(b'S'))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse('SELECT document FROM jsonb_values ORDER BY n')
                             + bind(results=[1]) + execute() + packet(b'S'))
                result = expanded_response(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
                expected = [None if canonical is None else b'\x01' + canonical for _, canonical in values]
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b'D'], expected)
            restored.kill()

    def test_jsonb_catalog_corruption_rejected_with_valid_checksum(self):
        base = self.copy('jsonb-corruption-base')
        server = self.start(base)
        self.ok(server, 'CREATE TABLE jsonb_values (document jsonb)')
        self.ok(server, "INSERT INTO jsonb_values VALUES ('{\"a\":1}')")
        server.kill()
        for label, value, error in [
            ('whitespace', ' {"a": 1}', 'noncanonical stored JSONB'),
            ('duplicate-key', '{"a": 1, "a": 2}', 'noncanonical stored JSONB'),
            ('key-order', '{"bb": 1, "a": 2}', 'noncanonical stored JSONB'),
            ('syntax', '[1,]', 'invalid stored JSONB'),
            ('unicode-zero', '"\\u0000"', 'invalid stored JSONB'),
        ]:
            with self.subTest(label=label):
                root = self.path / f'jsonb-corrupt-{label}'
                shutil.copytree(base, root)
                wal = self.file(root, 'wal')
                data = wal.read_bytes()
                offset = 40
                while offset < len(data):
                    last = offset
                    length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
                    offset += 56 + length
                catalog = self.latest_catalog(root, "wal")
                catalog['tables']['jsonb_values']['rows'] = [[{'Jsonb': value}]]
                payload = json.dumps(catalog).encode()
                fields = data[last + 8:last + 16] + struct.pack('!Q', len(payload))
                record = b'SQREC001' + fields + hashlib.sha256(fields + payload).digest() + payload
                wal.write_bytes(data[:last] + record)
                self.fails_startup(root, error)

    def test_array_shapes_bounds_and_nulls_survive_recovery(self):
        def array(dimensions, values):
            return (struct.pack('!iii', len(dimensions), int(None in values), 23)
                    + b''.join(struct.pack('!ii', length, lower) for length, lower in dimensions)
                    + b''.join(struct.pack('!i', -1) if value is None
                               else struct.pack('!ii', 4, value) for value in values))
        values = [None, array([], []), array([(3, -2)], [1, None, -4]),
                  array([(2, 0), (2, 7)], [1, 2, 3, 4])]
        for checkpoint in [1, 1000]:
            root = self.copy(f'array-values-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE array_values (id int, items integer[])')
            with server.client() as sock:
                for number, value in enumerate(values):
                    sock.sendall(parse('INSERT INTO array_values VALUES ($1, $2)', [23, 1007])
                                 + bind([struct.pack('!i', number), value], [1]) + execute() + packet(b'S'))
                    result = until_ready(sock)
                    self.assertFalse(any(tag == b'E' for tag, _ in result), result)
            server.kill()
            restored = self.start(root)
            with restored.client() as sock:
                sock.sendall(parse('SELECT items FROM array_values ORDER BY id')
                             + bind(results=[1]) + execute() + packet(b'S'))
                result = until_ready(sock)
                self.assertFalse(any(tag == b'E' for tag, _ in result), result)
                self.assertEqual([row_values(body)[0] for tag, body in result if tag == b'D'], values)
            restored.kill()

    def test_array_catalog_corruption_rejected_with_valid_checksum(self):
        base = self.copy('array-corruption-base')
        server = self.start(base)
        self.ok(server, 'CREATE TABLE array_values (items integer[])')
        self.ok(server, "INSERT INTO array_values VALUES ('{1}')")
        server.kill()
        for label, element, dimensions, values in [
            ('shape', 'Int4', [{'length': 2, 'lower': 1}], [{'Integer': 1}]),
            ('bounds', 'Int4', [{'length': 1, 'lower': 2147483647}], [{'Integer': 1}]),
            ('element', 'Text', [{'length': 1, 'lower': 1}], [{'Text': 'one'}]),
            ('value', 'Int4', [{'length': 1, 'lower': 1}], [{'Text': 'one'}]),
        ]:
            with self.subTest(label=label):
                root = self.path / f'array-corrupt-{label}'
                shutil.copytree(base, root)
                wal = self.file(root, 'wal')
                data = wal.read_bytes()
                offset = 40
                while offset < len(data):
                    last = offset
                    length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
                    offset += 56 + length
                catalog = self.latest_catalog(root, "wal")
                catalog['tables']['array_values']['rows'] = [[{'Array': {
                    'element': element, 'dimensions': dimensions, 'values': values}}]]
                payload = json.dumps(catalog).encode()
                fields = data[last + 8:last + 16] + struct.pack('!Q', len(payload))
                record = b'SQREC001' + fields + hashlib.sha256(fields + payload).digest() + payload
                wal.write_bytes(data[:last] + record)
                self.fails_startup(root, 'stored value does not match column type')

    def test_timestamp_catalog_corruption_rejected_with_valid_checksum(self):
        base = self.copy('timestamp-corruption-base')
        server = self.start(base)
        self.ok(server, 'CREATE TABLE instants (occurred timestamp(0))')
        self.ok(server, "INSERT INTO instants VALUES ('2000-01-01 00:00:00')")
        server.kill()
        for label, precision, value, error in [
            ('range', 0, 9_223_371_331_200_000_001, 'stored value does not match column type'),
            ('rounding', 0, 1, 'stored value does not match column type'),
            ('precision', 7, None, 'invalid stored column'),
        ]:
            with self.subTest(label=label):
                root = self.path / f'timestamp-corrupt-{label}'
                shutil.copytree(base, root)
                wal = self.file(root, 'wal')
                data = wal.read_bytes()
                offset = 40
                while offset < len(data):
                    last = offset
                    length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
                    offset += 56 + length
                catalog = self.latest_catalog(root, "wal")
                table = catalog['tables']['instants']
                table['columns'][0]['ty'] = {'Timestamp': precision}
                table['rows'] = [] if value is None else [[{'Timestamp': value}]]
                payload = json.dumps(catalog).encode()
                fields = data[last + 8:last + 16] + struct.pack('!Q', len(payload))
                record = b'SQREC001' + fields + hashlib.sha256(fields + payload).digest() + payload
                wal.write_bytes(data[:last] + record)
                self.fails_startup(root, error)

    def test_name_values_survive_restart(self):
        root = self.copy('name-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE catalog_names (label name)')
        self.ok(server, f"INSERT INTO catalog_names VALUES ('{'é' * 32}'), ('CaseSensitive'), (NULL)")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT label FROM catalog_names ORDER BY label'),
                         'CaseSensitive\n' + 'é' * 31 + '\n\n')

    def test_varchar_lengths_and_unicode_survive_restart(self):
        root = self.copy('varchar-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE labels (n int, label varchar(2), unrestricted varchar)')
        self.ok(server, "INSERT INTO labels VALUES (1, 'é東京'::varchar(2), 'long value'), (2, 'a  ', NULL)")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM labels ORDER BY n'), '1|é東|long value\n2|a |\n')
        result = restored.query("INSERT INTO labels VALUES (3, 'bad', 'rejected')")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('value too long for type character varying(2)', result.stderr)

    def test_qualified_relations_preserve_identity_after_recovery(self):
        for checkpoint in [1, 1000]:
            root = self.copy(f'qualified-relations-{checkpoint}')
            server = self.start(root, checkpoint=checkpoint)
            self.ok(server, 'CREATE TABLE public.named (id int)')
            self.ok(server, 'CREATE TABLE "public.named" (id int)')
            self.ok(server, 'INSERT INTO named VALUES (1)')
            self.ok(server, 'INSERT INTO public."public.named" VALUES (2)')
            server.kill()
            restored = self.start(root)
            self.assertEqual(self.ok(restored, 'SELECT named.id FROM public.named'), '1\n')
            self.assertEqual(self.ok(restored, 'SELECT * FROM "public.named"'), '2\n')
            self.ok(restored, 'DROP TABLE public.named')
            self.assertEqual(self.ok(restored, 'SELECT * FROM public."public.named"'), '2\n')

    def test_regproc_identities_survive_restart(self):
        root = self.copy('regproc-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE procedures (proc regproc)')
        self.ok(server, "INSERT INTO procedures VALUES ('booleq'), ('boolne'), ('-'), ('4294967295'), (NULL)")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT proc, proc::oid, proc IS NULL FROM procedures ORDER BY procedures.proc'),
                         '-|0|f\nbooleq|60|f\nboolne|84|f\n4294967295|4294967295|f\n||t\n')
        self.assertEqual(self.ok(restored, "SELECT proc::int, proc::bigint FROM procedures WHERE proc = '4294967295'"),
                         '-1|4294967295\n')

    def test_internal_char_bytes_survive_restart(self):
        root = self.copy('internal-char-values')
        server = self.start(root)
        self.ok(server, 'CREATE TABLE catalog_flags (flag "char")')
        self.ok(server, '''INSERT INTO catalog_flags VALUES (0::"char"), (127::"char"), ((-128)::"char"), ((-1)::"char"), (NULL)''')
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT flag::int, flag IS NULL FROM catalog_flags ORDER BY catalog_flags.flag'),
                         '0|f\n127|f\n-128|f\n-1|f\n|t\n')

    def test_extended_sync_commit_and_unsynchronized_crash_recovery(self):
        for disconnect_first in [False, True]:
            with self.subTest(disconnect_first=disconnect_first):
                root = self.copy(f'extended-recovery-{disconnect_first}')
                server = self.start(root)
                with server.client() as sock:
                    for number, label in [(2, b'synced'), (3, b'unsynchronized')]:
                        sock.sendall(parse('INSERT INTO ledger VALUES ($1, $2)', [23, 25])
                                     + bind([str(number).encode(), label]) + execute() + packet(b'H'))
                        self.assertEqual([message(sock) for _ in range(3)],
                                         [(b'1', b''), (b'2', b''), (b'C', b'INSERT 0 1\0')])
                        if number == 2:
                            sock.sendall(packet(b'S'))
                            self.assertEqual(until_ready(sock), [(b'Z', b'I')])
                    if disconnect_first:
                        sock.close()
                        # A second connection proves the disconnected owner released its lock.
                        self.assertEqual(self.ok(server, 'SELECT * FROM ledger ORDER BY n'),
                                         '1|seed\n2|synced\n')
                    server.kill()
                restored = self.start(root)
                self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'),
                                 '1|seed\n2|synced\n')
                restored.kill()

    def test_extended_sync_storage_failure_reports_error_and_poisons_database(self):
        root = self.copy('extended-sync-failure')
        server = self.start(root, binary=FAULTS, fault='sync_failure')
        with server.client() as sock:
            sock.sendall(parse('INSERT INTO ledger VALUES ($1, $2)', [23, 25])
                         + bind([b'2', b'uncertain']) + execute() + packet(b'H'))
            self.assertEqual([message(sock) for _ in range(3)],
                             [(b'1', b''), (b'2', b''), (b'C', b'INSERT 0 1\0')])
            sock.sendall(packet(b'S'))
            result = until_ready(sock)
            self.assertEqual([tag for tag, _ in result], [b'E', b'Z'])
            self.assertIn(b'C58030\0', result[0][1])
            self.assertIn(b'commit outcome uncertain', result[0][1])
            self.assertEqual(result[-1], (b'Z', b'I'))
            for sql in ['SELECT * FROM ledger', 'COMMIT']:
                sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                result = until_ready(sock)
                self.assertEqual([tag for tag, _ in result], [b'E', b'Z'])
                self.assertIn(b'C58030\0', result[0][1])

    def test_null_comparison_values_survive_restart(self):
        root = self.copy('null-comparison')
        server = self.start(root)
        self.ok(server, "INSERT INTO ledger VALUES (NULLIF(2, 3), LEAST('a', 'z')), (NULLIF(3, 3), GREATEST(NULL, 'z'))")
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'), '1|seed\n2|a\n|z\n')

    def test_view_transaction_publication_faults(self):
        points = ['before_wal_write', 'after_wal_header', 'after_wal_write', 'after_wal_sync',
                  'after_checkpoint_sync', 'after_checkpoint_rename',
                  'after_checkpoint_directory_sync', 'after_wal_truncate', 'after_publish']
        failures = ['short_write', 'disk_full', 'sync_failure']

        def command(sock, sql):
            sock.sendall(packet(b'Q', sql.encode() + b'\0'))
            events = until_ready(sock)
            self.assertFalse(any(tag == b'E' for tag, _ in events), (sql, events))
            return [row_values(body) for tag, body in events if tag == b'D']

        def state(server):
            ledger = self.ok(server, 'SELECT n,label FROM ledger ORDER BY n')
            view = server.query('SELECT * FROM crash_view ORDER BY n')
            if view.returncode:
                self.assertIn('does not exist', view.stderr)
                return ledger, None, None, None
            comment = self.ok(server, "SELECT description FROM pg_description WHERE objoid='crash_view'::regclass AND objsubid=0")
            identity = self.ok(server, "SELECT 'crash_view'::regclass::oid")
            return ledger, view.stdout, comment, identity

        for action in ['create', 'replace', 'drop']:
            base = self.copy(f'view-publication-{action}')
            server = self.start(base)
            if action != 'create':
                self.ok(server, 'CREATE VIEW crash_view AS SELECT n,label,0 AS generation FROM ledger')
                self.ok(server, "COMMENT ON VIEW crash_view IS 'old'")
            old = state(server)
            server.kill()
            preallocated = self.file(base, 'wal').read_bytes()[:8] == b'SQWAL002'
            selected = points + (['after_wal_boundary_write'] if preallocated else []) + failures
            for point in selected:
                with self.subTest(action=action, point=point):
                    root = self.path / f'view-publication-{action}-{point}'
                    shutil.copytree(base, root)
                    server = self.start(root, binary=FAULTS, fault=point, checkpoint=1, defer_fault=True)
                    with server.client() as sock:
                        command(sock, 'BEGIN')
                        if action == 'drop':
                            identity = old[3]
                            command(sock, 'DROP VIEW crash_view')
                            new = ('1|seed\n2|candidate\n', None, None, None)
                        else:
                            verb = 'CREATE VIEW' if action == 'create' else 'CREATE OR REPLACE VIEW'
                            command(sock, f'{verb} crash_view AS SELECT n,label,1 AS generation FROM ledger')
                            command(sock, "COMMENT ON VIEW crash_view IS 'new'")
                            identity = command(sock, "SELECT 'crash_view'::regclass::oid")[0][0].decode() + '\n'
                            new = ('1|seed\n2|candidate\n', '1|seed|1\n2|candidate|1\n', 'new\n', identity)
                            if action == 'replace':
                                self.assertEqual(identity, old[3])
                        command(sock, "INSERT INTO ledger VALUES (2,'candidate')")
                        # CREATE's OID reservation is durable already; fault the definition COMMIT.
                        self.assertFalse(server.event.exists())
                        server.arm_fault()
                        sock.sendall(packet(b'Q', b'COMMIT\0'))
                        if point in failures:
                            events = until_ready(sock)
                            self.assertTrue(any(tag == b'E' and b'C58030\0' in body for tag, body in events), events)
                            self.assertFalse(any(tag in [b'D', b'C'] for tag, _ in events), events)
                            for sql in ['SELECT * FROM ledger', 'COMMIT']:
                                sock.sendall(packet(b'Q', sql.encode() + b'\0'))
                                events = until_ready(sock)
                                self.assertTrue(any(tag == b'E' and b'C58030\0' in body for tag, body in events), events)
                                self.assertFalse(any(tag in [b'D', b'C'] for tag, _ in events), events)
                        else:
                            server.pause()
                            self.assertEqual(server.event.read_text(), point)
                            sock.settimeout(0.05)
                            with self.assertRaises(socket.timeout):
                                while True:
                                    tag, body = message(sock)
                                    self.assertNotIn(tag, [b'D', b'C', b'E', b'Z'], (tag, body))
                        server.kill()
                    restored = self.start(root)
                    actual = state(restored)
                    if point in ['before_wal_write', 'after_wal_header', 'short_write', 'disk_full'] or (preallocated and point == 'after_wal_write'):
                        self.assertEqual(actual, old)
                    elif point in ['after_wal_write', 'after_wal_boundary_write', 'sync_failure']:
                        self.assertIn(actual, [old, new])
                    else:
                        self.assertEqual(actual, new)
                    self.ok(restored, 'CREATE VIEW followup AS SELECT n FROM ledger')
                    self.assertGreater(int(self.ok(restored, "SELECT 'followup'::regclass::oid")), int(identity))
                    restored.kill()
                    again = self.start(root)
                    self.assertEqual(state(again), actual)
                    expected = '1\n2\n' if actual == new else '1\n'
                    self.assertEqual(self.ok(again, 'SELECT * FROM followup ORDER BY n'), expected)
                    again.kill()

    def test_primary_key_publication_faults(self):
        self.check_key_publication('ledger_pkey', 'ALTER TABLE ledger ADD PRIMARY KEY (n)',
                                   'ALTER TABLE ledger DROP CONSTRAINT ledger_pkey')

    def test_unique_index_publication_faults(self):
        self.check_key_publication('ledger_n_idx', 'CREATE UNIQUE INDEX ON ledger (n)',
                                   'DROP INDEX ledger_n_idx')

    def test_ordered_index_publication_faults(self):
        self.check_key_publication('ledger_n_idx', 'CREATE INDEX ON ledger (n)',
                                   'DROP INDEX ledger_n_idx', unique=False)

    def test_gin_array_publication_faults(self):
        self.check_key_publication('ledger_ids_idx', 'CREATE INDEX ON ledger USING gin (ids)',
                                   'DROP INDEX ledger_ids_idx', unique=False,
                                   extra_key=('ids bigint[]', '{1,1}', '{2,NULL}'))

    def test_brin_publication_faults(self):
        self.check_key_publication('ledger_ts_idx', 'CREATE INDEX ON ledger USING brin (ts)',
                                   'DROP INDEX ledger_ts_idx', unique=False,
                                   extra_key=('ts timestamp', '1999-12-31', '2000-01-01'))

    def check_key_publication(self, name, create_sql, drop_sql, unique=True, extra_key=None):
        identity_sql = f"SELECT '{name}'::regclass::oid"
        points = ['before_wal_write', 'after_wal_header', 'after_wal_write',
                  'after_wal_sync', 'after_checkpoint_sync', 'after_checkpoint_rename',
                  'after_checkpoint_directory_sync', 'after_wal_truncate', 'after_publish']
        failures = ['short_write', 'disk_full', 'sync_failure']

        def command(sock, sql):
            sock.sendall(packet(b'Q', sql.encode() + b'\0'))
            events = until_ready(sock)
            self.assertFalse(any(tag == b'E' for tag, _ in events), (sql, events))
            return [row_values(body) for tag, body in events if tag == b'D']

        def state(server):
            rows = self.ok(server, 'SELECT n,label FROM ledger ORDER BY n')
            identity = server.query(identity_sql)
            if identity.returncode:
                self.assertIn('does not exist', identity.stderr)
                return rows, None
            return rows, identity.stdout

        for action in ['add', 'drop']:
            base = self.copy(f'key-publication-{action}')
            server = self.start(base)
            candidate = "INSERT INTO ledger VALUES (2,'candidate')"
            if extra_key:
                column, first, second = extra_key
                self.ok(server, 'DROP TABLE ledger')
                self.ok(server, f'CREATE TABLE ledger (n int, label text, {column})')
                self.ok(server, f"INSERT INTO ledger VALUES (1,'seed','{first}')")
                candidate = f"INSERT INTO ledger VALUES (2,'candidate','{second}')"
            if action == 'drop':
                self.ok(server, create_sql)
            old = state(server)
            server.kill()
            preallocated = self.file(base, 'wal').read_bytes()[:8] == b'SQWAL002'
            selected = points + (['after_wal_boundary_write'] if preallocated else []) + failures
            for point in selected:
                with self.subTest(action=action, point=point):
                    root = self.path / f'key-publication-{action}-{point}'
                    shutil.copytree(base, root)
                    server = self.start(root, binary=FAULTS, fault=point, checkpoint=1, defer_fault=True)
                    with server.client() as sock:
                        command(sock, 'BEGIN')
                        if action == 'add':
                            command(sock, create_sql)
                            identity = command(sock, identity_sql)[0][0].decode() + '\n'
                            new_identity = identity
                        else:
                            identity = old[1]
                            command(sock, drop_sql)
                            new_identity = None
                        command(sock, candidate)
                        new = ('1|seed\n2|candidate\n', new_identity)
                        # Arm after durable identity reservation to fault COMMIT itself.
                        self.assertFalse(server.event.exists())
                        server.arm_fault()
                        sock.sendall(packet(b'Q', b'COMMIT\0'))
                        if point in failures:
                            events = until_ready(sock)
                            self.assertTrue(any(tag == b'E' and b'C58030\0' in body for tag, body in events), events)
                            self.assertFalse(any(tag in [b'D', b'C'] for tag, _ in events), events)
                        else:
                            server.pause()
                            self.assertEqual(server.event.read_text(), point)
                            sock.settimeout(0.05)
                            with self.assertRaises(socket.timeout):
                                while True:
                                    tag, body = message(sock)
                                    self.assertNotIn(tag, [b'D', b'C', b'E', b'Z'], (tag, body))
                        server.kill()
                    restored = self.start(root)
                    actual = state(restored)
                    if point in ['before_wal_write', 'after_wal_header', 'short_write', 'disk_full'] or (preallocated and point == 'after_wal_write'):
                        self.assertEqual(actual, old)
                    elif point in ['after_wal_write', 'after_wal_boundary_write', 'sync_failure']:
                        self.assertIn(actual, [old, new])
                    else:
                        self.assertEqual(actual, new)
                    with restored.client() as sock:
                        command(sock, 'BEGIN')
                        sock.sendall(packet(b'Q', b"INSERT INTO ledger (n,label) VALUES (1,'duplicate')\0"))
                        events = until_ready(sock)
                        errors = [body for tag, body in events if tag == b'E']
                        if actual[1] is None or not unique:
                            self.assertFalse(errors, events)
                        else:
                            self.assertEqual(len(errors), 1, events)
                            self.assertIn(b'C23505\0', errors[0])
                        command(sock, 'ROLLBACK')
                    self.ok(restored, 'CREATE TABLE followup (n integer)')
                    self.assertGreater(int(self.ok(restored, "SELECT 'followup'::regclass::oid")), int(identity))
                    restored.kill()
                    again = self.start(root)
                    self.assertEqual(state(again), actual)
                    again.kill()

    def test_crash_boundaries(self):
        points = ['before_wal_write', 'after_wal_header', 'after_wal_write', 'after_wal_sync',
                  'after_checkpoint_sync', 'after_checkpoint_rename',
                  'after_checkpoint_directory_sync', 'after_wal_truncate', 'after_publish']
        for point in points:
            with self.subTest(point=point):
                root = self.copy(point)
                server = self.start(root, binary=FAULTS, fault=point, checkpoint=1)
                with server.client() as sock:
                    sock.sendall(packet(b'Q', b"INSERT INTO ledger VALUES (2, 'candidate')\0"))
                    server.pause()
                    server.kill()
                restored = self.start(root)
                actual = self.ok(restored, 'SELECT * FROM ledger ORDER BY n')
                if point in ['before_wal_write', 'after_wal_header']:
                    self.assertEqual(actual, '1|seed\n')
                elif point == 'after_wal_write':
                    self.assertIn(actual, ['1|seed\n', '1|seed\n2|candidate\n'])
                else:
                    self.assertEqual(actual, '1|seed\n2|candidate\n')
                self.ok(restored, "INSERT INTO ledger VALUES (3, 'later')")
                restored.kill()
                again = self.start(root)
                self.assertTrue(self.ok(again, 'SELECT * FROM ledger ORDER BY n').endswith('3|later\n'))
                again.kill()

    def test_injected_io_errors_never_acknowledge_and_poison_database(self):
        for fault in ['short_write', 'disk_full', 'sync_failure']:
            with self.subTest(fault=fault):
                root = self.copy(fault)
                server = self.start(root, binary=FAULTS, fault=fault)
                result = server.query("INSERT INTO ledger VALUES (2, 'candidate')")
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn('INSERT 0', result.stdout)
                self.assertIn('commit outcome uncertain', result.stderr)
                result = server.query('SELECT * FROM ledger')
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('database unavailable', result.stderr)
                self.assertNotEqual(server.query('COMMIT').returncode, 0)
                server.kill()
                restored = self.start(root)
                actual = self.ok(restored, 'SELECT * FROM ledger ORDER BY n')
                if fault == 'sync_failure':
                    self.assertIn(actual, ['1|seed\n', '1|seed\n2|candidate\n'])
                else:
                    self.assertEqual(actual, '1|seed\n')
                restored.kill()

    def test_checkpoint_reduces_wal_and_restores_schema(self):
        root = self.copy('checkpoint')
        server = self.start(root, checkpoint=1)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'checkpointed')")
        self.assertEqual(self.file(root, 'wal').stat().st_size, 40)
        self.assertGreater(self.file(root, 'checkpoint').stat().st_size, 40)
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger ORDER BY n'), '1|seed\n2|checkpointed\n')

    def test_corrupt_record_and_incomplete_checkpoint_fail_closed(self):
        root = self.copy('corrupt-wal')
        wal = self.file(root, 'wal')
        data = bytearray(wal.read_bytes()); data[-1] ^= 1; wal.write_bytes(data)
        self.fails_startup(root, 'checksum mismatch')
        root = self.copy('corrupt-checkpoint')
        server = self.start(root, checkpoint=1)
        self.ok(server, "INSERT INTO ledger VALUES (2, 'checkpointed')")
        server.kill()
        checkpoint = self.file(root, 'checkpoint')
        checkpoint.write_bytes(checkpoint.read_bytes()[:-5])
        self.fails_startup(root, 'checkpoint is empty or truncated')

    def test_torn_suffix_is_reported_and_removed(self):
        root = self.copy('torn')
        wal = self.file(root, 'wal')
        original = wal.stat().st_size
        with wal.open('ab') as output:
            output.write(b'SQREC')
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT * FROM ledger'), '1|seed\n')
        self.assertEqual(wal.stat().st_size, original)
        self.assertIn('discarding torn WAL suffix', restored.log_path.read_text())

    def test_valid_checksum_does_not_bypass_catalog_validation(self):
        root = self.copy('invalid-catalog')
        wal = self.file(root, 'wal')
        data = wal.read_bytes(); offset = 40
        while offset < len(data):
            last = offset
            length = struct.unpack('!Q', data[offset + 16:offset + 24])[0]
            offset += 56 + length
        catalog = self.latest_catalog(root, "wal")
        catalog['tables']['ledger']['rows'][0][0] = {'Text': 'wrong type'}
        payload = json.dumps(catalog).encode()
        fields = data[last + 8:last + 16] + struct.pack('!Q', len(payload))
        record = b'SQREC001' + fields + hashlib.sha256(fields + payload).digest() + payload
        wal.write_bytes(data[:last] + record)
        self.fails_startup(root, 'stored value does not match column type')

    def test_single_owner_private_permissions_and_unknown_version(self):
        root = self.copy('owner')
        server = self.start(root)
        self.fails_startup(root, 'already locked')
        self.assertEqual(self.ok(server, 'SELECT * FROM ledger'), '1|seed\n')
        server.kill()
        for path in [root, *root.rglob('*')]:
            self.assertEqual(path.stat().st_mode & 0o077, 0, str(path))
        manifest = root / 'FORMAT'
        content = json.loads(manifest.read_text()); content['format_version'] = 999
        manifest.write_text(json.dumps(content))
        self.fails_startup(root, 'unsupported storage format version')

    def test_symlink_and_legacy_volatile_directory_rejected(self):
        root = self.copy('symlink')
        external = self.path / 'external'; external.write_bytes(b'unchanged')
        wal = self.file(root, 'wal'); wal.unlink(); wal.symlink_to(external)
        self.fails_startup(root, 'symlinks are not allowed')
        self.assertEqual(external.read_bytes(), b'unchanged')
        root = self.copy('dangling-checkpoint')
        self.file(root, 'wal').with_name('checkpoint').symlink_to(self.path / 'missing')
        self.fails_startup(root, 'symlinks are not allowed')
        legacy = self.path / 'legacy'; legacy.mkdir(mode=0o700)
        (legacy / 'VOLATILE').write_text('old format')
        self.fails_startup(legacy, 'unrecognized or incompletely initialized')

    def test_multiple_databases_restore_without_cli_repetition(self):
        root = self.path / 'multiple'
        server = self.start(root, extra=['--database', 'other'])
        self.ok(server, 'CREATE TABLE separate (n int)', 'other')
        self.ok(server, 'INSERT INTO separate VALUES (17)', 'other')
        server.kill()
        restored = self.start(root)
        self.assertEqual(self.ok(restored, 'SELECT n FROM separate', 'other'), '17\n')
        self.assertNotEqual(restored.query('SELECT n FROM separate').returncode, 0)

    def test_storage_failure_blocks_other_databases_in_same_directory(self):
        root = self.path / 'shared-failure'
        server = self.start(root, extra=['--database', 'other'])
        self.ok(server, 'CREATE TABLE ledger (n int)')
        self.ok(server, 'CREATE TABLE stable (n int)', 'other')
        server.kill()
        failing = self.start(root, binary=FAULTS, fault='sync_failure')
        self.assertNotEqual(failing.query('INSERT INTO ledger VALUES (1)').returncode, 0)
        result = failing.query('SELECT * FROM stable', 'other')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('data-directory storage failure', result.stderr)
        self.assertNotEqual(failing.query('COMMIT', 'other').returncode, 0)

    def test_private_permissions_and_missing_or_unexpected_files(self):
        root = self.copy('public-mode')
        root.chmod(0o755)
        self.fails_startup(root, 'owner-only')
        root = self.copy('missing-wal')
        self.file(root, 'wal').unlink()
        self.fails_startup(root, 'No such file')
        root = self.copy('unexpected-file')
        (root / 'unknown').write_text('do not ignore')
        self.fails_startup(root, 'unexpected data-directory entry')

    def test_normal_build_ignores_fault_environment(self):
        root = self.copy('normal-build')
        server = self.start(root, fault='before_wal_write')
        self.ok(server, "INSERT INTO ledger VALUES (2, 'normal')")
        self.assertFalse(server.event.exists())

    def test_relative_directory_initialization(self):
        server = self.start(Path('relative-store'), cwd=self.path)
        self.ok(server, 'CREATE TABLE relative_test (n int)')
        self.ok(server, 'INSERT INTO relative_test VALUES (9)')
        server.kill()
        restored = self.start(self.path / 'relative-store')
        self.assertEqual(self.ok(restored, 'SELECT * FROM relative_test'), '9\n')


if __name__ == '__main__':
    unittest.main(verbosity=2)
