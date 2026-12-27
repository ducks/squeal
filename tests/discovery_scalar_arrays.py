"""Compare text array discovery, wire output and storage across restarts."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import socket
import tempfile

from array_cases import _conversation, binary_array, literal, text_array
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


CASES = [
    ('xml', 143, '{NULL}'),  # Reference server lacks libxml.
    ('point', 1017, text_array(['(1,2)', None])),
    ('lseg', 1018, text_array(['[(1,2),(3,4)]', None])),
    ('path', 1019, text_array(['[(1,2),(3,4)]', None])),
    ('box', 1020, '{{(0,0),(1,1);NULL};{"(5,6),(3,4)";(9,8),(2,3)}}'),
    ('polygon', 1027, text_array(['((0,1),(2,3),(4,5))', None])),
    ('line', 629, text_array(['{1,2,-3.5}', None])),
    ('cidr', 651, text_array(['192.168.1.0/24', None])),
    ('circle', 719, text_array(['<(1,2),3>', None])),
    ('money', 791, text_array(['$1,234.56', None])),
    ('macaddr', 1040, text_array(['08:00:2B:01:02:03', None])),
    ('macaddr8', 775, text_array(['08:00:2B:01:02:03', None])),
    ('bpchar', 1014, text_array(['x', None])),
    ('time', 1183, text_array(['01:02:03', None])),
    ('interval', 1187, text_array(['1 day 2 hours', None])),
]


SCALARS = [
    ('xml', 142, None), ('point', 600, b'1,2'), ('lseg', 601, b'1,2,3,4'),
    ('path', 602, b'[(1,2),(3,4)]'), ('box', 603, b'0,1,4,2'),
    ('polygon', 604, b'1,2,3,4'), ('line', 628, b'{1,2,3}'),
    ('cidr', 650, b'10.0.0.0/8'), ('circle', 718, b'<(1,2),3>'),
    ('money', 790, b'-1234.125'), ('macaddr', 829, b'08002b010203'),
    ('macaddr8', 774, b'08002b0102030405'),
    ('bpchar', 1042, b'b  '), ('time', 1083, b'12:03:04.5'),
    ('interval', 1186, b'1 year 2 mons 3 days'),
]


def check_binary_rejection(client):
    for source, target, value in [(1, 0, binary_array(603, [], [])), (0, 1, b'{}')]:
        assert error_code(client.parse('SELECT $1::box[]', [1020])) is None
        events = client.bind([value], [source], [target])
        if target and error_code(events) is None:
            events = client.execute()
        assert error_code(events) == '0A000', events
        client.sync()


def observe(port, restart=False, native=False):
    out = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            out.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            for ty, oid, text in SCALARS:
                sql = f'SELECT $1::{ty} AS value'
                out.append((sql, _conversation(client, sql, oid, text, 0, 0)))
            check("SELECT bpcharin('雪',1042,7), bpcharin('x   ',1042,6), 'x  '::bpchar::text")
            assert error_code(query(client, "SELECT bpcharin('abc',1042,6)")) == '22001'
            columns = ','.join(f'c{i} {ty}[]' for i, (ty, _, _) in enumerate(CASES))
            check(f'CREATE TABLE scalar_arrays ({columns})')
            values = []
            for ty, oid, text in CASES:
                values.append(literal(text))
                sql = f'SELECT $1::{ty}[] AS value'
                out.append((sql, _conversation(client, sql, oid, text.encode(), 0, 0)))
            check(f"INSERT INTO scalar_arrays VALUES ({','.join(values)})")
            oids = ','.join(str(oid) for _, oid, _ in CASES)
            check(f'SELECT oid,typname,typelem,typdelim,typinput FROM pg_type WHERE oid IN ({oids}) ORDER BY oid')
            if native:
                check_binary_rejection(client)
                assert error_code(query(client, "SELECT '<unclosed>'::xml")) == '2200N'
                assert error_code(query(client, "SELECT '<!DOCTYPE x><x/>'::xml")) == '0A000'
                assert error_code(query(client, "SELECT DISTINCT '1,2'::point")) == '0A000'
                xml = text_array(['<x a="1"/>', None])
                events = query(client, f"SELECT {literal(xml)}::xml[]")
                assert rows(events) == [[xml]], events
        check('SELECT * FROM scalar_arrays')
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--reference-only', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='squeal-scalar-arrays-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        layouts = [] if args.reference_only else ['append', 'preallocated']
        for layout in layouts:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
    print(json.dumps(dict(observations=len(expected), layouts=len(layouts), upstream_pass_credit=0)))


if __name__ == '__main__':
    main()
