"""Exercise bounded unnamed extended queries through real TCP frames."""
import socket
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from wire_server import ROOT, exact, message, packet, until_ready


def parse(sql, types=(), name=b''):
    return packet(b'P', name + b'\0' + sql.encode() + b'\0'
                  + struct.pack('!H', len(types))
                  + b''.join(struct.pack('!I', oid) for oid in types))


def bind(values=(), formats=(), results=(), portal=b'', statement=b''):
    data = portal + b'\0' + statement + b'\0'
    data += struct.pack('!H', len(formats))
    data += b''.join(struct.pack('!H', value) for value in formats)
    data += struct.pack('!H', len(values))
    for value in values:
        data += struct.pack('!i', -1 if value is None else len(value))
        if value is not None:
            data += value
    data += struct.pack('!H', len(results))
    data += b''.join(struct.pack('!H', value) for value in results)
    return packet(b'B', data)


def execute(limit=0, portal=b''):
    return packet(b'E', portal + b'\0' + struct.pack('!I', limit))


def row_values(data):
    count = struct.unpack_from('!H', data)[0]
    offset, values = 2, []
    for _ in range(count):
        length = struct.unpack_from('!i', data, offset)[0]
        offset += 4
        if length == -1:
            values.append(None)
        else:
            if length < 0 or offset + length > len(data):
                raise AssertionError('invalid DataRow length')
            values.append(data[offset:offset + length])
            offset += length
    if offset != len(data):
        raise AssertionError('trailing DataRow bytes')
    return values


def columns(data):
    count = struct.unpack_from('!H', data)[0]
    offset, result = 2, []
    for _ in range(count):
        end = data.index(b'\0', offset)
        name = data[offset:end].decode()
        table, attribute, oid, size, modifier, fmt = struct.unpack_from('!IhIhih', data, end + 1)
        result.append((name, table, attribute, oid, size, modifier, fmt))
        offset = end + 19
    if offset != len(data):
        raise AssertionError('trailing RowDescription bytes')
    return result


class ExtendedWireTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.log = open(Path(cls.tmp.name) / 'extended.log', 'w')
        cls.process = subprocess.Popen(
            [str(ROOT / 'target/debug/squeal'), '--listen', '127.0.0.1:0'],
            stdout=subprocess.PIPE, stderr=cls.log, text=True,
        )
        line = cls.process.stdout.readline().strip()
        if not line.startswith('Squeal listening on '):
            cls.process.terminate()
            cls.process.wait(timeout=10)
            cls.process.stdout.close()
            cls.log.close()
            diagnostic = (Path(cls.tmp.name) / 'extended.log').read_text()
            cls.tmp.cleanup()
            raise AssertionError(f'No server listening address: {line!r}\n{diagnostic}')
        cls.port = int(line.rsplit(':', 1)[1])

    @classmethod
    def tearDownClass(cls):
        cls.process.terminate()
        cls.process.wait(timeout=10)
        cls.process.stdout.close()
        cls.log.close()
        cls.tmp.cleanup()
        if cls.process.returncode != 0:
            raise AssertionError(f'server exit {cls.process.returncode}')

    def connect(self):
        sock = socket.create_connection(('127.0.0.1', self.port), timeout=5)
        self.addCleanup(sock.close)
        data = struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0\0'
        sock.sendall(struct.pack('!I', len(data) + 4) + data)
        self.assertEqual(until_ready(sock)[-1], (b'Z', b'I'))
        return sock

    def ready(self, sock, frames, status=b'I'):
        sock.sendall(frames + packet(b'S'))
        result = until_ready(sock)
        self.assertEqual(result[-1], (b'Z', status), result)
        return result

    def no_error(self, result):
        self.assertFalse(any(tag == b'E' for tag, _ in result), result)

    def error(self, result, code=None):
        errors = [data for tag, data in result if tag == b'E']
        self.assertEqual(len(errors), 1, result)
        if code is not None:
            self.assertIn(b'C' + code.encode() + b'\0', errors[0])

    def query(self, sock, sql):
        sock.sendall(packet(b'Q', sql.encode() + b'\0'))
        result = until_ready(sock)
        self.no_error(result)
        return [row_values(data) for tag, data in result if tag == b'D']

    def flushed(self, sock, frames):
        sock.sendall(frames + packet(b'H'))
        result = []
        for _ in range(128):
            item = message(sock)
            result.append(item)
            if item[0] in (b'C', b'E', b'I'):
                return result
        self.fail('missing command completion')

    def silent(self, sock):
        sock.settimeout(0.05)
        try:
            with self.assertRaises(socket.timeout):
                sock.recv(1)
        finally:
            sock.settimeout(5)

    def test_inferred_metadata_and_text_values(self):
        sock = self.connect()
        result = self.ready(sock, parse('SELECT $1::int AS number, $2 AS label')
                            + packet(b'D', b'S\0')
                            + bind([b'42', 'café 東京'.encode()])
                            + packet(b'D', b'P\0') + execute())
        self.assertEqual([tag for tag, _ in result],
                         [b'1', b't', b'T', b'2', b'T', b'D', b'C', b'Z'])
        self.assertEqual(result[1][1], struct.pack('!HII', 2, 23, 25))
        for data in [result[2][1], result[4][1]]:
            self.assertEqual([(c[0], c[3], c[6]) for c in columns(data)],
                             [('number', 23, 0), ('label', 25, 0)])
        self.assertEqual(row_values(result[5][1]), [b'42', 'café 東京'.encode()])
        self.assertEqual(result[6], (b'C', b'SELECT 1\0'))

    def test_failed_block_allows_empty_description_and_exit(self):
        sock = self.connect()
        self.query(sock, 'BEGIN')
        self.error(self.ready(sock, parse('SELECT $1::int') + bind([b'invalid']), b'E'), '22P02')
        empty = self.ready(sock, parse('') + packet(b'D', b'S\0'), b'E')
        self.assertEqual([tag for tag, _ in empty], [b'1', b't', b'n', b'Z'])
        self.error(self.ready(sock, bind(), b'E'), '25P02')
        result = self.ready(sock, parse('ROLLBACK') + packet(b'D', b'S\0')
                            + bind() + packet(b'D', b'P\0') + execute())
        self.no_error(result)
        self.assertEqual([tag for tag, _ in result], [b'1', b't', b'n', b'2', b'n', b'C', b'Z'])
        self.assertIn((b'C', b'ROLLBACK\0'), result)

    def test_binary_and_text_formats_and_nulls(self):
        sock = self.connect()
        types = [16, 23, 20, 25]
        binary = [b'\1', struct.pack('!i', -2147483648),
                  struct.pack('!q', 9223372036854775807), '東京'.encode()]
        textual = [b't', b'-2147483648', b'9223372036854775807', '東京'.encode()]
        for input_formats, inputs in [([], textual), ([0], textual), ([1], binary),
                                      ([1, 0, 1, 0], [binary[0], textual[1], binary[2], textual[3]])]:
            for output_formats in [[], [0], [1], [1, 0, 1, 0]]:
                with self.subTest(input=input_formats, output=output_formats):
                    result = self.ready(sock, parse('SELECT $1, $2, $3, $4', types)
                                        + bind(inputs, input_formats, output_formats)
                                        + packet(b'D', b'P\0') + execute())
                    self.no_error(result)
                    formats = output_formats * 4 if len(output_formats) == 1 else output_formats or [0] * 4
                    description = next(data for tag, data in result if tag == b'T')
                    self.assertEqual([c[6] for c in columns(description)], formats)
                    expected = [binary[i] if fmt else textual[i] for i, fmt in enumerate(formats)]
                    self.assertEqual([row_values(data) for tag, data in result if tag == b'D'], [expected])
        result = self.ready(sock, parse('SELECT $1, $2, $3, $4', types)
                            + bind([None] * 4, [1], [1]) + execute())
        self.no_error(result)
        self.assertEqual([row_values(data) for tag, data in result if tag == b'D'], [[None] * 4])
        result = self.ready(sock, parse('SELECT $1', [16])
                            + bind([b'\2'], [1], [1]) + execute())
        self.no_error(result)
        self.assertEqual([row_values(data) for tag, data in result if tag == b'D'], [[b'\1']])

    def test_parse_describe_do_not_execute_and_statement_survives_sync(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE ext_prepare (n int)')
        result = self.ready(sock, parse('INSERT INTO ext_prepare VALUES ($1)', [23])
                            + packet(b'D', b'S\0'))
        self.assertEqual([tag for tag, _ in result], [b'1', b't', b'n', b'Z'])
        observer = self.connect()
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_prepare'), [])
        result = self.ready(sock, bind([b'7']) + packet(b'D', b'P\0') + execute())
        self.assertEqual([tag for tag, _ in result], [b'2', b'n', b'C', b'Z'])
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_prepare'), [[b'7']])

    def test_flush_does_not_commit_and_error_discards_until_sync(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE ext_abort (n int)')
        result = self.flushed(sock, parse('INSERT INTO ext_abort VALUES (1)') + bind() + execute())
        self.assertEqual([tag for tag, _ in result], [b'1', b'2', b'C'])
        self.silent(sock)
        result = self.flushed(sock, parse('SELECT missing'))
        self.error(result, '42703')
        observer = self.connect()
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_abort'), [])
        result = self.ready(sock, packet(b'Q', b'INSERT INTO ext_abort VALUES (99)\0')
                            + packet(b'H') + packet(b'C', b'P\0')
                            + parse('SELECT 99') + bind() + execute())
        self.assertEqual(result, [(b'Z', b'I')])
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_abort'), [])
        result = self.ready(sock, parse('INSERT INTO ext_abort VALUES (2)') + bind() + execute())
        self.no_error(result)
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_abort'), [[b'2']])

    def test_bind_does_not_execute_and_explicit_sync_keeps_portal(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE ext_bind_only (n int)')
        result = self.ready(sock, parse('INSERT INTO ext_bind_only VALUES (1)') + bind())
        self.assertEqual(result, [(b'1', b''), (b'2', b''), (b'Z', b'I')])
        observer = self.connect()
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_bind_only'), [])
        self.no_error(self.ready(sock, parse('BEGIN') + bind() + execute(), b'T'))
        result = self.ready(sock, parse('INSERT INTO ext_bind_only VALUES (2)') + bind(), b'T')
        self.assertEqual(result, [(b'1', b''), (b'2', b''), (b'Z', b'T')])
        self.no_error(self.ready(sock, execute(), b'T'))
        self.no_error(self.ready(sock, parse('COMMIT') + bind() + execute()))
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_bind_only'), [[b'2']])

    def test_utility_parse_and_describe_do_not_execute(self):
        sock = self.connect()
        result = self.ready(sock, parse('CREATE TABLE ext_utility (n int)') + packet(b'D', b'S\0'))
        self.assertEqual(result, [(b'1', b''), (b't', struct.pack('!H', 0)),
                                  (b'n', b''), (b'Z', b'I')])
        observer = self.connect()
        self.query(observer, 'CREATE TABLE ext_utility (n int)')
        self.error(self.ready(sock, bind() + execute()), '42P07')

    def test_bind_and_execute_failures_rollback_prior_write(self):
        for suffix, frames, code in [
            ('bind', parse('SELECT $1::int') + bind([b'bad']), '22P02'),
            ('execute', parse("SELECT 'bad'::text::int") + bind() + execute(), '22P02'),
        ]:
            with self.subTest(phase=suffix):
                sock = self.connect()
                table = 'ext_fail_' + suffix
                self.query(sock, f'CREATE TABLE {table} (n int)')
                self.no_error(self.flushed(sock, parse(f'INSERT INTO {table} VALUES (1)') + bind() + execute()))
                result = self.ready(sock, frames)
                self.error(result, code)
                self.assertEqual(self.query(sock, f'SELECT n FROM {table}'), [])

    def test_begin_promotes_and_explicit_failure_retains_status(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE ext_explicit (n int)')
        self.no_error(self.flushed(sock, parse('INSERT INTO ext_explicit VALUES (1)') + bind() + execute()))
        self.no_error(self.ready(sock, parse('BEGIN') + bind() + execute(), b'T'))
        self.no_error(self.ready(sock, parse('SELECT n FROM ext_explicit') + bind() + execute(), b'T'))
        self.error(self.ready(sock, parse('SELECT missing'), b'E'), '42703')
        observer = self.connect()
        self.assertEqual(self.query(observer, 'SELECT n FROM ext_explicit'), [])
        self.error(self.ready(sock, parse('SELECT 1'), b'E'), '25P02')
        result = self.ready(sock, parse('COMMIT') + bind() + execute())
        self.no_error(result)
        self.assertIn((b'C', b'ROLLBACK\0'), result)

    def test_control_boundary_before_sync_and_disconnect_rollback(self):
        for control in ['COMMIT', 'ROLLBACK']:
            sock = self.connect()
            table = 'ext_boundary_' + control.lower()
            self.query(sock, f'CREATE TABLE {table} (n int)')
            self.no_error(self.flushed(sock, parse('BEGIN') + bind() + execute()))
            self.no_error(self.flushed(sock, parse(f'INSERT INTO {table} VALUES (1)') + bind() + execute()))
            self.no_error(self.flushed(sock, parse(control) + bind() + execute()))
            observer = self.connect()
            expected = [[b'1']] if control == 'COMMIT' else []
            self.assertEqual(self.query(observer, f'SELECT n FROM {table}'), expected)
            self.no_error(self.flushed(sock, parse(f'INSERT INTO {table} VALUES (2)') + bind() + execute()))
            sock.sendall(packet(b'X'))
            self.assertEqual(sock.recv(1), b'')
            self.assertEqual(self.query(observer, f'SELECT n FROM {table}'), expected)

    def test_close_and_portal_lifetime(self):
        sock = self.connect()
        result = self.ready(sock, parse('SELECT 1') + bind() + packet(b'C', b'P\0')
                            + bind() + execute() + packet(b'C', b'S\0'))
        self.assertEqual([tag for tag, _ in result], [b'1', b'2', b'3', b'2', b'D', b'C', b'3', b'Z'])
        self.error(self.ready(sock, bind()), '26000')
        self.no_error(self.ready(sock, parse('SELECT 2') + bind() + execute()))
        self.error(self.ready(sock, execute()), '34000')
        self.no_error(self.ready(sock, bind() + execute()))

    def test_named_objects_and_suspension_are_explicitly_unsupported(self):
        for frames in [parse('SELECT 1', name=b'named'),
                       parse('SELECT 1') + bind(portal=b'named'),
                       parse('SELECT 1') + bind() + execute(1)]:
            sock = self.connect()
            self.error(self.ready(sock, frames), '0A000')
            self.no_error(self.ready(sock, parse('SELECT 42') + bind() + execute()))

    def test_portal_owns_bound_query_independently_of_statement(self):
        sock = self.connect()
        result = self.ready(sock, parse('SELECT 1') + bind() + parse('SELECT 2')
                            + packet(b'C', b'S\0') + execute() + execute())
        self.no_error(result)
        self.assertEqual([row_values(data) for tag, data in result if tag == b'D'], [[b'1']])
        self.assertEqual([data for tag, data in result if tag == b'C'],
                         [b'SELECT 1\0', b'SELECT 0\0'])
        self.error(self.ready(sock, bind()), '26000')
        result = self.ready(sock, packet(b'C', b'S\0') + packet(b'C', b'P\0'))
        self.assertEqual(result, [(b'3', b''), (b'3', b''), (b'Z', b'I')])

    def test_failed_parse_removes_old_unnamed_statement(self):
        sock = self.connect()
        self.no_error(self.ready(sock, parse('SELECT 1')))
        self.error(self.ready(sock, parse('SELECT missing')), '42703')
        self.error(self.ready(sock, bind()), '26000')

    def test_bad_bind_counts_formats_and_lengths_recover(self):
        malformed = [
            bind([], []),
            bind([b'1', b'2']),
            bind([b'1'], [0, 0]),
            bind([b'1'], [2]),
            bind([b'1'], [], [2]),
            bind([b'1'], [], [0, 0]),
            packet(b'B', b'\0\0' + struct.pack('!HHi', 0, 1, -2) + struct.pack('!H', 0)),
            packet(b'B', b'\0\0' + struct.pack('!HHi', 0, 1, 2147483647)),
            packet(b'B', bind([b'1'])[5:] + b'extra'),
        ]
        for frame in malformed:
            with self.subTest(frame=frame.hex()):
                sock = self.connect()
                result = self.ready(sock, parse('SELECT $1::int') + frame + execute())
                self.error(result)
                self.assertFalse(any(tag == b'D' for tag, _ in result), result)
                self.no_error(self.ready(sock, parse('SELECT 42') + bind() + execute()))

    def test_bad_binary_values_and_text_encoding(self):
        for oid, value, fmt in [
            (16, b'', 1), (23, b'\0' * 3, 1),
            (20, b'\0' * 9, 1), (25, b'\xff', 1),
            (25, b'zero\0byte', 0), (23, b'2147483648', 0),
        ]:
            sock = self.connect()
            result = self.ready(sock, parse('SELECT $1', [oid]) + bind([value], [fmt]) + execute())
            self.error(result)
            self.no_error(self.ready(sock, parse('SELECT 1') + bind() + execute()))

    def test_binary_length_and_embedded_zero_error_codes(self):
        for oid, value, fmt, code in [
            (23, b'\0' * 3, 1, '08P01'),
            (23, b'\0' * 5, 1, '22P03'),
            (20, b'\0' * 7, 1, '08P01'),
            (20, b'\0' * 9, 1, '22P03'),
            (23, b'1\0ignored', 0, '22021'),
        ]:
            with self.subTest(oid=oid, value=value, format=fmt):
                sock = self.connect()
                self.error(self.ready(sock, parse('SELECT $1', [oid])
                                      + bind([value], [fmt]) + execute()), code)

    def test_result_format_error_is_deferred_until_a_row_is_encoded(self):
        sock = self.connect()
        result = self.flushed(sock, parse('SELECT 1') + bind(results=[2]) + execute())
        self.assertEqual([tag for tag, _ in result], [b'1', b'2', b'E'])
        self.error(result, '22023')
        self.assertEqual(self.ready(sock, b''), [(b'Z', b'I')])
        result = self.ready(sock, parse('SELECT 1 LIMIT 0') + bind(results=[2]) + execute())
        self.no_error(result)
        self.assertIn((b'C', b'SELECT 0\0'), result)
        self.assertFalse(any(tag == b'D' for tag, _ in result))

    def test_repeated_insert_execute_errors_without_double_writing(self):
        sock = self.connect()
        self.query(sock, 'CREATE TABLE ext_repeat (n int)')
        result = self.ready(sock, parse('INSERT INTO ext_repeat VALUES (1)')
                            + bind() + execute() + execute())
        self.error(result, '55000')
        self.assertEqual([data for tag, data in result if tag == b'C'], [b'INSERT 0 1\0'])
        self.assertEqual(self.query(sock, 'SELECT n FROM ext_repeat'), [])

    def test_describe_select_obeys_failed_explicit_state(self):
        sock = self.connect()
        self.no_error(self.ready(sock, parse('BEGIN') + bind() + execute(), b'T'))
        self.no_error(self.ready(sock, parse('SELECT 1'), b'T'))
        self.error(self.ready(sock, bind(results=[2]) + execute(), b'E'), '22023')
        self.error(self.ready(sock, packet(b'D', b'S\0'), b'E'), '25P02')
        self.no_error(self.ready(sock, parse('ROLLBACK') + bind() + execute()))

    def test_parse_only_does_not_count_as_an_executed_implicit_block(self):
        sock = self.connect()
        result = self.ready(sock, parse('SELECT 1') + parse('COMMIT') + bind() + execute())
        self.no_error(result)
        self.assertEqual([tag for tag, _ in result], [b'1', b'1', b'2', b'N', b'C', b'Z'])
        self.assertIn(b'C25P01\0', result[3][1])
        self.assertEqual(result[4], (b'C', b'COMMIT\0'))

    def test_truncated_inner_payload_and_unknown_oid_recover(self):
        for frames in [packet(b'P', b'\0SELECT 1\0\0\1'),
                       parse('SELECT $1', [999999]),
                       packet(b'D', b'X\0'), packet(b'C', b'X\0'),
                       packet(b'E', b'\0\0'), packet(b'P', b'no terminator')]:
            sock = self.connect()
            self.error(self.ready(sock, frames))
            self.no_error(self.ready(sock, parse('SELECT 1') + bind() + execute()))

    def test_outer_framing_failure_closes_connection(self):
        for size in [0, 3, 1048577, 4294967295]:
            sock = self.connect()
            sock.sendall(b'P' + struct.pack('!I', size))
            first = sock.recv(1)
            if first:
                self.assertEqual(first, b'E')
                length = struct.unpack('!I', exact(sock, 4))[0]
                self.assertGreaterEqual(length, 4)
                self.assertLessEqual(length, 1048576)
                exact(sock, length - 4)
                self.assertEqual(sock.recv(1), b'')


if __name__ == '__main__':
    unittest.main()
