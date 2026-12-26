"""Compare scalar-backed array discovery, retained values and wire codecs."""
from contextlib import closing
import json
import socket
from pathlib import Path
import tempfile

from array_cases import _conversation, literal, text_array
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


CASES = [
    ('bool', 1000, ['true', 'no']),
    ('bytea', 1001, [r'\xdead00', r'\x']),
    ('"char"', 1002, ['x', 'y']),
    ('int2', 1005, ['-32768', '32767']),
    ('oid', 1028, ['0', '4294967295']),
    ('float4', 1021, ['-0', '1.25']),
    ('float8', 1022, ['-4.5', 'Infinity']),
    ('date', 1182, ['1999-12-31', '2024-02-29']),
    ('timestamp', 1115, ['2000-01-01 00:00:01', '2026-01-01 12:13:14.123456']),
    ('timestamptz', 1185, ['1999-12-31 23:59:58+00', '2000-01-01 08:00:00+08']),
    ('uuid', 2951, ['01234567-89ab-cdef-0123-456789abcdef']),
    ('json', 199, ['[1,2]', '{"key": "abc"}']),
    ('jsonb', 3807, ['{"k":[1,true]}', 'null']),
    ('numeric', 1231, ['123.400', '-56.78']),
    ('tsvector', 3643, ['rain:1 sun:2', 'snow']),
    ('numrange', 3907, ['[1.25,2.00)', 'empty']),
    ('tsrange', 3909, ['[2001-01-01,2001-02-01)', 'empty']),
    ('tstzrange', 3911, ['[2001-01-01 01:00+02,2001-02-01 04:00+00)', 'empty']),
    ('daterange', 3913, ['(2024-02-28,2024-03-01]', 'empty']),
    ('int8range', 3927, ['(2147483648,9999999999]', 'empty']),
    ('varbit', 1563, ['101', '']),
    ('pg_catalog.bit', 1561, ['1', '0']),
    ('int4range', 3905, ['[1,5)', 'empty']),
]


def observe(port, restart=False):
    out = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            out.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            columns = ','.join(f'c{i} {ty}[]' for i, (ty, _, _) in enumerate(CASES))
            check(f'CREATE TABLE typed_arrays ({columns})')
            values = []
            for ty, oid, inputs in CASES:
                text = text_array([*inputs, None])
                values.append(literal(text))
                sql = f'SELECT $1::{ty}[] AS value'
                for fmt in [0, 1]:
                    response = _conversation(client, sql, oid, text.encode(), 0, fmt)
                    out.append((sql, fmt, response))
                if ty not in ('numeric', 'tsvector', 'numrange'):
                    # One column, so skip the count and field length to reuse array_send.
                    binary = next(bytes.fromhex(data)[6:] for tag, data in response if tag == 'D')
                    out.append((sql, _conversation(client, sql, oid, binary, 1, 0)))
            check(f"INSERT INTO typed_arrays VALUES ({','.join(values)})")
            oids = ','.join(str(oid) for _, oid, _ in CASES)
            check(f'SELECT oid,typname,typelem,typinput FROM pg_type WHERE oid IN ({oids}) ORDER BY oid')
        check('SELECT * FROM typed_arrays')
    return out


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-discovery-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
    print(json.dumps(dict(comparisons=len(expected), layouts=2, upstream_pass_credit=0)))


if __name__ == '__main__':
    main()
