"""Bounded unnamed-protocol reference observations, never an application DB."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time
import extended_transaction_reference as transaction


class Client(transaction.Client):
    def read_until(self, tags):
        result = []
        deadline = time.monotonic() + 10
        while len(result) < 256:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError('reference response deadline exceeded')
            self.sock.settimeout(min(remaining, 5))
            tag = transaction.exact(self.sock, 1).decode()
            size = struct.unpack('!I', transaction.exact(self.sock, 4))[0]
            if not 4 <= size <= 1048576:
                raise ValueError(f'invalid frame length {size}')
            data = transaction.exact(self.sock, size - 4)
            event = {'tag': tag, 'body_hex': data.hex()}
            if tag == 'K':
                self.backend_pid = struct.unpack('!I', data[:4])[0]
            elif tag in ('E', 'N'):
                event['fields'] = {x[:1].decode(): x[1:].decode() for x in data.split(b'\0') if x}
            elif tag == 'Z':
                event['status'] = data.decode()
            elif tag == 'C':
                event['command'] = data[:-1].decode()
            elif tag == 't':
                count = struct.unpack('!H', data[:2])[0]
                event['parameter_oids'] = list(struct.unpack(f'!{count}I', data[2:]))
            elif tag == 'D':
                count = struct.unpack('!H', data[:2])[0]
                pos, values = 2, []
                for _ in range(count):
                    size = struct.unpack('!i', data[pos:pos + 4])[0]
                    pos += 4
                    values.append(None if size == -1 else data[pos:pos + size].hex())
                    if size >= 0:
                        pos += size
                event['value_hex'] = values
            elif tag == 'T':
                count = struct.unpack('!H', data[:2])[0]
                pos, columns = 2, []
                for _ in range(count):
                    end = data.index(b'\0', pos)
                    name = data[pos:end].decode()
                    table, attr, oid, length, modifier, fmt = struct.unpack('!IhIhih', data[end + 1:end + 19])
                    columns.append({'name': name, 'table': table, 'attribute': attr,
                                    'oid': oid, 'length': length, 'modifier': modifier, 'format': fmt})
                    pos = end + 19
                event['columns'] = columns
            self.events.append({'direction': 'backend', **event})
            result.append(event)
            if tag in tags:
                return result
        raise ValueError('reference message limit exceeded')

    def parse(self, sql, oids=()):
        self.send('P', b'\0' + sql.encode() + b'\0' + struct.pack('!H', len(oids)) + b''.join(struct.pack('!I', n) for n in oids))
        self.send('H')
        return self.read_until({'1', 'E'})

    def bind(self, values=(), formats=(), results=()):
        body = b'\0\0' + struct.pack('!H', len(formats)) + b''.join(struct.pack('!H', n) for n in formats)
        body += struct.pack('!H', len(values))
        for value in values:
            body += struct.pack('!i', -1 if value is None else len(value)) + (value or b'')
        body += struct.pack('!H', len(results)) + b''.join(struct.pack('!H', n) for n in results)
        self.send('B', body)
        self.send('H')
        return self.read_until({'2', 'E'})

    def describe(self, target):
        self.send('D', target.encode() + b'\0')
        self.send('H')
        return self.read_until({'T', 'n', 'E'})

    def execute(self, limit=0):
        self.send('E', b'\0' + struct.pack('!I', limit))
        self.send('H')
        return self.read_until({'C', 'I', 's', 'E'})

    def close_target(self, target):
        self.send('C', target.encode() + b'\0')
        self.send('H')
        return self.read_until({'3', 'E'})


def run(port):
    records = []

    def case(name, fn):
        c = Client(port)
        try:
            fn(c)
            c.sync()
            records.append({'name': name, 'events': c.events})
        finally:
            c.close()

    def typed(c, binary):
        c.parse('SELECT $1 AS b, $2 AS n, $3 AS big, $4 AS label', [16, 23, 20, 25])
        c.describe('S')
        values = [b'\x01', struct.pack('!i', -42), struct.pack('!q', 2147483648), 'café'.encode()] if binary else [b'true', b'-42', b'2147483648', 'café'.encode()]
        c.bind(values, [int(binary)], [int(binary)])
        c.describe('P')
        c.execute()
        c.execute()
    case('text_types_and_repeat_execute', lambda c: typed(c, False))
    case('binary_types_and_repeat_execute', lambda c: typed(c, True))

    def inferred(c):
        c.parse('SELECT $1::int, $2::bigint, $3::bool, $4::text', [0])
        c.describe('S')
        c.bind([None] * 4)
        c.describe('P')
        c.execute()
    case('inferred_oid_metadata_and_nulls', inferred)

    def empty(c):
        c.parse('')
        c.describe('S')
        c.bind()
        c.describe('P')
        c.execute()
        c.execute()
    case('empty_statement', empty)

    def bad_bind(c, sql, oids, values, formats=(), results=()):
        c.parse(sql, oids)
        replies = c.bind(values, formats, results)
        if replies[-1]['tag'] == '2':
            c.execute()
    cases = [
        ('parameter_count', [b'bad', b'2'], [], []),
        ('format_count_before_decode', [b'bad'], [0, 0], []),
        ('invalid_input_format', [b'1'], [2], []),
        ('invalid_input_format_null', [None], [2], []),
        ('binary_int_short', [b'\x01'], [1], []),
        ('binary_int_long', [b'\0' * 5], [1], []),
        ('text_int_invalid', [b'bad'], [], []),
        ('text_int_nul', [b'1\0junk'], [], []),
        ('result_count', [b'1'], [], [0, 0]),
        ('decode_before_result_count', [b'bad'], [], [0, 0]),
        ('invalid_result_format', [b'1'], [], [2]),
    ]
    for name, values, formats, results in cases:
        case(name, lambda c, v=values, f=formats, r=results: bad_bind(c, 'SELECT $1', [23], v, f, r))
    case('binary_bool_nonzero', lambda c: (c.parse('SELECT $1', [16]), c.bind([b'\x02'], [1], [1]), c.execute()))
    case('binary_text_invalid_utf8', lambda c: bad_bind(c, 'SELECT $1', [25], [b'\xff'], [1]))
    case('binary_text_nul', lambda c: bad_bind(c, 'SELECT $1', [25], [b'a\0b'], [1]))

    def replacement(c):
        c.parse('SELECT 1')
        c.bind()
        c.parse('SELECT 2')
        c.describe('P')
        c.execute()
        c.bind()
        c.execute()
    case('parse_replacement_preserves_bound_portal', replacement)

    def sync_lifetime(c):
        c.parse('SELECT 1')
        c.bind()
        c.sync()
        c.describe('S')
        c.describe('P')
        c.sync()
        c.bind()
        c.execute()
    case('sync_keeps_statement_removes_portal', sync_lifetime)

    def close_statement(c):
        c.parse('SELECT 1')
        c.bind()
        c.close_target('S')
        c.execute()
        c.describe('S')
    case('close_statement_keeps_portal', close_statement)
    case('close_missing_statement', lambda c: c.close_target('S'))
    case('close_missing_portal', lambda c: c.close_target('P'))

    def close_portal(c):
        c.parse('SELECT 1')
        c.bind()
        c.close_target('P')
        c.describe('S')
        c.execute()
    case('close_portal_keeps_statement', close_portal)

    def explicit_sync(c):
        c.query('BEGIN')
        c.parse('SELECT 1')
        c.bind()
        c.sync()
        c.describe('P')
        c.execute()
        c.query('ROLLBACK')
    case('explicit_sync_keeps_portal', explicit_sync)

    def bind_failure(c):
        c.parse('SELECT $1', [23])
        c.bind([b'bad'])
        c.sync()
        c.describe('S')
        c.describe('P')
        c.sync()
        c.bind([b'7'])
        c.execute()
    case('bind_error_keeps_statement_clears_portal', bind_failure)
    case('invalid_parameter_oid', lambda c: c.parse('SELECT $1', [999999]))
    case('multiple_statements_parse', lambda c: c.parse('SELECT 1; SELECT 2'))
    def control(c, sql):
        c.parse(sql)
        c.describe('S')
        c.bind()
        c.describe('P')
        c.execute()
    case('idle_commit', lambda c: control(c, 'COMMIT'))
    case('idle_rollback', lambda c: control(c, 'ROLLBACK'))
    case('parse_only_then_commit', lambda c: (c.parse('SELECT 1'), control(c, 'COMMIT')))

    def failed_describe(c):
        c.query('BEGIN')
        c.parse('SELECT $1', [23])
        c.bind([b'bad'])
        c.sync()
        c.describe('S')
    case('describe_select_in_failed_explicit_block', failed_describe)

    def failed_bind(c, sql):
        c.query('BEGIN')
        c.parse('SELECT missing')
        c.sync()
        parsed = c.parse(sql)
        if parsed[-1]['tag'] == '1':
            c.describe('S')
            bound = c.bind()
            if bound[-1]['tag'] == '2':
                c.describe('P')
                c.execute()
    case('bind_empty_in_failed_explicit_block', lambda c: failed_bind(c, ''))
    case('bind_commit_in_failed_explicit_block', lambda c: failed_bind(c, 'COMMIT'))
    case('bind_rollback_in_failed_explicit_block', lambda c: failed_bind(c, 'ROLLBACK'))

    def describe_ownership(c):
        observer = Client(port)
        try:
            c.parse('SELECT 1')
            c.sync()
            observer.query(f'SELECT xact_start IS NOT NULL FROM pg_stat_activity WHERE pid = {c.backend_pid}')
            c.describe('S')
            observer.query(f'SELECT xact_start IS NOT NULL FROM pg_stat_activity WHERE pid = {c.backend_pid}')
            c.sync()
            observer.query(f'SELECT xact_start IS NOT NULL FROM pg_stat_activity WHERE pid = {c.backend_pid}')
            c.events.append({'direction': 'observer', 'events': observer.events})
        finally:
            observer.close()
    case('describe_statement_starts_transaction_after_sync', describe_ownership)

    def unknown_parse(c):
        c.parse('SELECT $1 IS NULL')
        c.sync()
        c.describe('S')
    case('unresolved_parse_leaves_no_statement', unknown_parse)

    def repeat_insert(c):
        c.query('CREATE TEMP TABLE repeat_probe (n int)')
        c.parse('INSERT INTO repeat_probe VALUES (1)')
        c.bind()
        c.execute()
        c.execute()
        c.sync()
        c.query('SELECT n FROM repeat_probe')
    case('repeat_insert_execute', repeat_insert)
    case('invalid_result_format_zero_rows', lambda c: bad_bind(c, 'SELECT $1 LIMIT 0', [23], [b'1'], [], [2]))

    def failed_replacement(c):
        c.parse('SELECT 1')
        c.bind()
        c.parse('SELECT missing')
        c.sync()
        c.describe('S')
        c.sync()
        c.describe('P')
    case('failed_parse_replacement_clears_statement_and_portal', failed_replacement)
    return {'server_version': 180007, 'cases': records}


def main():
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    with tempfile.TemporaryDirectory(prefix='squeal-extended-protocol-') as tmp:
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC')
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        data = Path(tmp) / 'data'
        subprocess.run([str(transaction.BIN / 'initdb'), '-D', str(data), '--no-locale', '--encoding=UTF8', '--auth=trust', '--username=tester'], env=env, stdout=subprocess.DEVNULL, check=True, timeout=30)
        with (Path(tmp) / 'postgres.log').open('w') as log:
            process = subprocess.Popen([str(transaction.BIN / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(port), '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 10
                while True:
                    ready = subprocess.run([str(transaction.BIN / 'pg_isready'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], env=env, stdout=subprocess.DEVNULL, timeout=3)
                    if ready.returncode == 0:
                        break
                    if process.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError('reference startup failed')
                    time.sleep(.05)
                # Verify the binary pin independently of the protocol observations.
                version = subprocess.run([str(transaction.BIN / 'psql'), '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres', '-XAtc', 'SHOW server_version_num'], env=env, capture_output=True, text=True, check=True, timeout=5)
                assert version.stdout.strip() == '180007', version.stdout
                print(json.dumps(run(port), indent=2))
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


if __name__ == '__main__':
    main()
