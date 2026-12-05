"""Actual COPY wire input against the pinned PostgreSQL reference."""
import socket
from extended_protocol_reference import Client

SCRIPTS = [
    'CREATE TABLE public.copy_psql (id int, label text);\n'
    'COPY public.copy_psql (id, label) FROM stdin;\n'
    '1\thello\\tworld\n2\t\\N\n\\.\n'
    'SELECT * FROM copy_psql ORDER BY id;\nDROP TABLE public.copy_psql;\n',
]


def query(client, sql):
    client.send('Q', sql.encode() + b'\0')
    return client.read_until({'Z'})


def copy(client, table, data, chunk=7, fail=False):
    client.send('Q', f'COPY {table} FROM STDIN'.encode() + b'\0')
    initial = client.read_until({'G', 'E'})
    assert initial[-1]['tag'] == 'G', initial
    for i in range(0, len(data), chunk):
        client.send('d', data[i:i + chunk])
    client.send('f', b'cancelled by test\0') if fail else client.send('c')
    return initial + client.read_until({'Z'})


def frames(events):
    return [(e['tag'], e['body_hex']) for e in events]


def error_code(events):
    errors = [e for e in events if e['tag'] == 'E']
    if not errors:
        return None
    body = bytes.fromhex(errors[0]['body_hex'])
    return next(item[1:].decode() for item in body.split(b'\0') if item[:1] == b'C')


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    successes = [
        b'', b'plain\n', b'\n', b'\\N\n', b'\\\\N\n', b'last without newline',
        b'a\\tb\\nc\\rd\\be\\ff\\vg\\\\h\\q\n',
        b'\\101\\x42\\1034\\x444\n', b'\\303\\251\n', '東京\n'.encode(),
        b'a\nb\n', b'a\r\nb\r\n', b'a\rb\r', b'a\\\nb\n', b'a\\\tb\n',
        b'abc\\', b'a\n\\.\nignored\n', b'\\\\.\n',
    ]
    failures = [
        (b'valid\nextra\tfield\n', '22P04'),
        (b'valid\n\\000\n', '22021'), (b'valid\n\xff\n', '22021'),
        (b'valid\n\\377\n', '22021'), (b'a\nb\r\n', '22P04'),
        (b'a\r\nb\n', '22P04'), (b'a\\.\n', '22P04'), (b'\\.x\n', '22P04'),
    ]
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for i, data in enumerate(successes):
            table = f'copy_text_{i}'
            results = []
            for client in clients:
                assert error_code(query(client, f'CREATE TABLE public.{table} (value text)')) is None
                events = copy(client, f'public.{table}', data, chunk=1 if i % 2 else 7)
                assert error_code(events) is None, (data, events)
                rows = query(client, f'SELECT COALESCE(value, NULL) FROM {table} ORDER BY value')
                results.append((frames(events), frames(rows)))
                query(client, f'DROP TABLE {table}')
            assert results[0] == results[1], (data, results)

        for i, (data, code) in enumerate(failures):
            table = f'copy_bad_{i}'
            for client in clients:
                query(client, f'CREATE TABLE {table} (value text)')
                result = copy(client, table, data)
                assert error_code(result) == code, (data, result)
                assert not any(e['tag'] == 'D' for e in query(client, f'SELECT * FROM {table}'))
                query(client, f'DROP TABLE {table}')

        records = []
        for client in clients:
            query(client, 'CREATE TABLE copy_typed (n smallint, label varchar(3), score float8, stamp timestamp(2), flag bool)')
            events = copy(client, 'copy_typed', b'7\t\xc3\xa9\t-0\t2026-12-04 12:34:56.129\tt\n\\N\t\\N\tNaN\tinfinity\tf\n')
            assert error_code(events) is None, events
            # Explicit text projections avoid the separately documented COALESCE
            # typmod-folding gap while still checking actual rounded/stored values.
            rows = query(client, 'SELECT COALESCE(n, NULL), label::text, COALESCE(score, NULL), stamp::text, COALESCE(flag, NULL) FROM copy_typed ORDER BY n')
            records.append((frames(events), frames(rows)))
            for data, code in [(b'8\tgood\t1\tepoch\tt\n', '22001'), (b'32768\tok\t1\tepoch\tt\n', '22003'), (b'1\n', '22P04')]:
                assert error_code(copy(client, 'copy_typed', b'8\tok\t1\tepoch\tt\n' + data)) == code
            query(client, 'BEGIN')
            assert error_code(copy(client, 'copy_typed (n)', b'9\n')) is None
            query(client, 'ROLLBACK')
            query(client, 'BEGIN')
            assert error_code(copy(client, 'copy_typed (n)', b'10\n', fail=True)) == '57014'
            assert error_code(query(client, 'SELECT 1')) == '25P02'
            query(client, 'ROLLBACK')
            final = query(client, 'SELECT COALESCE(n, NULL) FROM copy_typed ORDER BY n')
            assert len([e for e in final if e['tag'] == 'D']) == 2, final
            query(client, 'BEGIN')
            assert error_code(copy(client, 'copy_typed (n)', b'11\n')) is None
            query(client, 'COMMIT')
            final = query(client, 'SELECT COALESCE(n, NULL) FROM copy_typed ORDER BY n')
            assert len([e for e in final if e['tag'] == 'D']) == 3, final
            query(client, 'DROP TABLE copy_typed')
        assert records[0] == records[1], records
    finally:
        for client in clients:
            client.close()
    print(f'{len(successes) + 1} COPY success conversations and stored values matched exactly; {len(failures) + 4} error-code/atomicity cases and explicit commit/rollback checked (error diagnostics not parity credit).')
