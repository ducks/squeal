"""Exercise Squeal with real upstream psql and wire frames over TCP."""
import os
import socket
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path
import minmax_cases
import nullif_cases

ROOT = Path(__file__).resolve().parent.parent


def packet(tag, data=b''):
    return tag + struct.pack('!I', len(data) + 4) + data


def exact(sock, count):
    data = b''
    while len(data) < count:
        part = sock.recv(count - len(data))
        if not part:
            raise EOFError('peer closed')
        data += part
    return data


def message(sock):
    tag = exact(sock, 1)
    size = struct.unpack('!I', exact(sock, 4))[0]
    if not 4 <= size <= 1048576:
        raise AssertionError(f'invalid response size {size}')
    return tag, exact(sock, size - 4)


def until_ready(sock):
    messages = []
    while True:
        item = message(sock)
        messages.append(item)
        if item[0] == b'Z':
            return messages


class WireTest(unittest.TestCase):
    def setUp(self):
        # Connection-limit cleanup is asynchronous. Each test gets its own
        # listener so a saturated server cannot reject the next test's startup.
        self.tmp = tempfile.TemporaryDirectory()
        self.log = open(Path(self.tmp.name) / 'server.log', 'w')
        self.process = subprocess.Popen(
            [str(ROOT / 'target/debug/squeal'), '--listen', '127.0.0.1:0'],
            stdout=subprocess.PIPE, stderr=self.log, text=True,
        )
        line = self.process.stdout.readline().strip()
        if not line.startswith('Squeal listening on '):
            raise AssertionError(line)
        self.port = int(line.rsplit(':', 1)[1])

    def tearDown(self):
        self.process.terminate()
        self.process.wait(timeout=10)
        self.process.stdout.close()
        self.log.close()
        self.tmp.cleanup()
        if self.process.returncode != 0:
            raise AssertionError(f'server exit {self.process.returncode}')

    def connect(self):
        sock = socket.create_connection(('127.0.0.1', self.port), timeout=5)
        self.addCleanup(sock.close)
        return sock

    def startup(self, sock, version=196608, extra=b'', fragmented=False):
        data = struct.pack('!I', version) + b'user\0tester\0database\0postgres\0' + extra + b'\0'
        frame = struct.pack('!I', len(data) + 4) + data
        if fragmented:
            for byte in frame:
                sock.sendall(bytes([byte]))
        else:
            sock.sendall(frame)
        return until_ready(sock)

    def psql(self, version='3.0', query='SELECT 1', minimum='3.0'):
        env = {key: value for key, value in os.environ.items() if not key.startswith('PG')}
        env.update(HOME=self.tmp.name, LC_ALL='C')
        return subprocess.run(
            [str(ROOT / '.cache/reference/install/bin/psql'), '-X', '-w', '-At',
             '-d', f'host=127.0.0.1 port={self.port} user=tester dbname=postgres '
                   f'sslmode=disable gssencmode=disable connect_timeout=3 '
                   f'max_protocol_version={version} min_protocol_version={minimum}',
             '-c', query], capture_output=True, text=True, timeout=10, env=env,
        )

    def test_real_psql_and_negotiation(self):
        for version in ['3.0', '3.2']:
            result = self.psql(version, 'SELECT -2147483649;')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '-2147483649\n')
        result = self.psql('3.2', minimum='3.2')
        self.assertNotEqual(result.returncode, 0)

    def test_connection_limit(self):
        connections = [self.connect() for _ in range(64)]
        try:
            for sock in connections:
                self.startup(sock)
            extra = self.connect()
            self.assertEqual(extra.recv(1), b'')
        finally:
            for sock in connections:
                sock.close()

    def test_typed_rows_and_recovery(self):
        sock = self.connect()
        self.startup(sock)
        sock.sendall(packet(b'Q', b'SAVEPOINT unsupported\0'))
        errors = until_ready(sock)
        self.assertEqual(errors[0][0], b'E')
        self.assertIn(b'C25P01\0', errors[0][1])
        sock.sendall(packet(b'Q', b'SELECT 42\0'))
        result = until_ready(sock)
        self.assertEqual([tag for tag, _ in result], [b'T', b'D', b'C', b'Z'])
        self.assertEqual(struct.unpack('!i', result[0][1][17:21])[0], 23)
        self.assertEqual(result[1][1], struct.pack('!hi', 1, 2) + b'42')
        sock.sendall(packet(b'X'))
        self.assertEqual(sock.recv(1), b'')

    def test_coalesce_result_types(self):
        sock = self.connect()
        self.startup(sock)
        for expression, oid, value in [
            ('COALESCE(NULL, NULL)', 25, None),
            ('COALESCE(NULL, false)', 16, b'f'),
            ('COALESCE(NULL, 0)', 23, b'0'),
            ('COALESCE(1, NULL::bigint)', 20, b'1'),
            ('COALESCE(NULL::bigint, 1)', 20, b'1'),
            ('COALESCE(NULL, 1)::bigint::text', 25, b'1'),
        ]:
            for empty in [False, True]:
                query = f'SELECT {expression}' + (' WHERE false' if empty else '')
                sock.sendall(packet(b'Q', query.encode() + b'\0'))
                result = until_ready(sock)
                self.assertEqual(result[0][0], b'T', result)
                description = result[0][1]
                start = description.index(b'\0', 2) + 1
                self.assertEqual(description[2:start - 1], b'coalesce')
                self.assertEqual(struct.unpack('!i', description[start + 6:start + 10])[0], oid)
                rows = [data for tag, data in result if tag == b'D']
                expected = struct.pack('!hi', 1, -1 if value is None else len(value)) + (value or b'')
                self.assertEqual(rows, [] if empty else [expected])

    def test_null_comparison_result_types(self):
        sock = self.connect()
        self.startup(sock)
        for expression, oid, value, label in nullif_cases.WIRE_CASES + minmax_cases.WIRE_CASES:
            for empty in [False, True]:
                query = f'SELECT {expression}' + (' WHERE false' if empty else '')
                sock.sendall(packet(b'Q', query.encode() + b'\0'))
                result = until_ready(sock)
                self.assertEqual(result[0][0], b'T', (query, result))
                description = result[0][1]
                start = description.index(b'\0', 2) + 1
                self.assertEqual(description[2:start - 1], label.encode(), query)
                self.assertEqual(struct.unpack('!i', description[start + 6:start + 10])[0], oid, query)
                rows = [data for tag, data in result if tag == b'D']
                expected = struct.pack('!hi', 1, -1 if value is None else len(value)) + (value or b'')
                self.assertEqual(rows, [] if empty else [expected], query)

    def test_join_schema_and_duplicate_matches(self):
        sock = self.connect()
        self.startup(sock)
        for sql in [
            'CREATE TABLE wire_join_a (n int)', 'CREATE TABLE wire_join_b (n bigint)',
            'INSERT INTO wire_join_a VALUES (1), (1), (NULL)',
            'INSERT INTO wire_join_b VALUES (1), (1), (2)',
        ]:
            sock.sendall(packet(b'Q', sql.encode() + b'\0'))
            result = until_ready(sock)
            self.assertFalse(any(tag == b'E' for tag, _ in result), result)
        for predicate, count in [('a.n = b.n', 4), ('false', 0), ('NULL', 0)]:
            query = f'SELECT a.n, b.n FROM wire_join_a AS a INNER JOIN wire_join_b AS b ON {predicate}'
            sock.sendall(packet(b'Q', query.encode() + b'\0'))
            result = until_ready(sock)
            self.assertEqual(result[0][0], b'T', result)
            description = result[0][1]
            self.assertEqual(struct.unpack('!h', description[:2])[0], 2)
            position = 2
            for oid in [23, 20]:
                start = description.index(b'\0', position) + 1
                self.assertEqual(description[position:start - 1], b'n')
                self.assertEqual(struct.unpack('!i', description[start + 6:start + 10])[0], oid)
                position = start + 18
            rows = [data for tag, data in result if tag == b'D']
            expected = struct.pack('!hi', 2, 1) + b'1' + struct.pack('!i', 1) + b'1'
            self.assertEqual(rows, [expected] * count)
            self.assertIn((b'C', f'SELECT {count}\0'.encode()), result)

    def test_fragmented_startup_and_coalesced_queries(self):
        sock = self.connect()
        self.startup(sock, fragmented=True)
        sock.sendall(packet(b'Q', b'SELECT 7\0') + packet(b'Q', b'SELECT 8\0'))
        for value in [b'7', b'8']:
            rows = [data for tag, data in until_ready(sock) if tag == b'D']
            self.assertEqual(rows, [struct.pack('!hi', 1, 1) + value])

    def test_ssl_gss_and_protocol_options(self):
        sock = self.connect()
        for code in [80877104, 80877103]:
            sock.sendall(struct.pack('!II', 8, code))
            self.assertEqual(exact(sock, 1), b'N')
        replies = self.startup(sock, version=196610, extra=b'_pq_.unknown\0yes\0')
        self.assertEqual(replies[0], (b'v', struct.pack('!II', 196608, 1) + b'_pq_.unknown\0'))

    def test_unknown_startup_parameter(self):
        sock = self.connect()
        data = struct.pack('!I', 196608) + b'user\0tester\0options\0-c foo=bar\0\0'
        sock.sendall(struct.pack('!I', len(data) + 4) + data)
        tag, data = message(sock)
        self.assertEqual(tag, b'E')
        self.assertIn(b'C0A000\0', data)
        self.assertEqual(sock.recv(1), b'')

    def test_invalid_frames_and_early_eof_do_not_break_listener(self):
        for size in [0, 3, 10001, 0xffffffff]:
            sock = self.connect()
            sock.sendall(struct.pack('!I', size))
            self.assertEqual(sock.recv(1), b'')
            sock.close()
        sock = self.connect()
        sock.sendall(b'\x00\x00')
        sock.close()
        for tag, size in [(b'Q', 0), (b'Q', 3), (b'Q', 4194305), (b'Q', 0xffffffff),
                          (b'P', 1048577), (b'B', 1048577), (b'd', 1048577)]:
            sock = self.connect()
            self.startup(sock)
            sock.sendall(tag + struct.pack('!I', size))
            self.assertEqual(sock.recv(1), b'')
            sock.close()
        self.assertEqual(self.psql().stdout, '1\n')

    def test_simple_query_at_four_mib(self):
        sock = self.connect()
        self.startup(sock)
        sock.sendall(packet(b'Q', b'CREATE TABLE payload (body text)\0'))
        self.assertEqual(until_ready(sock)[0][0], b'C')
        prefix, suffix = b"INSERT INTO payload VALUES ('", b"')\0"
        size = 4 * 1024 * 1024 - 4 - len(prefix) - len(suffix)
        sock.sendall(packet(b'Q', prefix + b'x' * size + suffix))
        self.assertEqual(until_ready(sock)[0], (b'C', b'INSERT 0 1\0'))
        sock.sendall(packet(b'Q', b'SELECT char_length(body) FROM payload\0'))
        self.assertEqual(until_ready(sock)[1][1][6:], str(size).encode())

    def test_unsupported_protocol_major(self):
        sock = self.connect()
        sock.sendall(struct.pack('!II', 8, 262144))
        tag, data = message(sock)
        self.assertEqual(tag, b'E')
        self.assertIn(b'C0A000\0', data)
        self.assertEqual(sock.recv(1), b'')

    def test_independent_sessions(self):
        first, second = self.connect(), self.connect()
        a, b = self.startup(first), self.startup(second)
        keys = [[data for tag, data in replies if tag == b'K'][0] for replies in [a, b]]
        self.assertNotEqual(keys[0], keys[1])
        first.close()
        second.sendall(packet(b'Q', b'SELECT 2\0'))
        self.assertEqual([data for tag, data in until_ready(second) if tag == b'D'],
                         [struct.pack('!hi', 1, 1) + b'2'])

    def test_invalid_query_encoding_recovers(self):
        sock = self.connect()
        self.startup(sock)
        sock.sendall(packet(b'Q', b'\xff\0'))
        self.assertIn(b'C22021\0', until_ready(sock)[0][1])
        sock.sendall(packet(b'Q', b'SELECT 3\0'))
        self.assertEqual(until_ready(sock)[-1], (b'Z', b'I'))

    def test_tables_visible_across_sessions_and_failed_inserts_atomic(self):
        statements = [
            'CREATE TABLE "Switch Board" ("true" bool, label text, weight int)',
            "INSERT INTO \"Switch Board\" VALUES (true, 'alpha', 7), (null, 'beta', 2)",
        ]
        for statement in statements:
            result = self.psql(query=statement)
            self.assertEqual(result.returncode, 0, result.stderr)
        result = self.psql(query="INSERT INTO \"Switch Board\" VALUES (false, 'must roll back', 1), (bool 'wrong', 'invalid', 4)")
        self.assertNotEqual(result.returncode, 0)
        result = self.psql(query='SELECT label, "true" IS UNKNOWN FROM "Switch Board" ORDER BY weight')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, 'beta|t\nalpha|f\n')
        self.assertEqual(self.psql(query='DROP TABLE "Switch Board"').returncode, 0)


if __name__ == '__main__':
    unittest.main(verbosity=2)
