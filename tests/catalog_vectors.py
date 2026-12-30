"""Compare PostgreSQL catalog vector text input, wire metadata and durable rows."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import socket
import tempfile

from array_cases import _conversation, literal, text_array
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


TYPES = [
    ('int2vector', 22, 1006, '-32768 +0000 32767'),
    ('oidvector', 30, 1013, '-2147483648 0 4294967295 -1'),
]
VALID = {
    'int2vector': ['010 08', '1 \t2', '1 \t'],
    'oidvector': ['1-2', '1+2', '1\t2', '1\t', '1\n2', '1-0x11+010', '018', '0b10 0XFF'],
}
INVALID = {
    'int2vector': ['1-2', '1+2', '1\t2', '1\t', '1\n2', '0x10'],
    'oidvector': ['0o10', '0x', '1+ 2'],
}
OVERFLOW = {
    'int2vector': ['32768', '-32769', '32768x'],
    'oidvector': ['4294967296', '-2147483649', '4294967296x'],
}


def observe(port, restart=False):
    out = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, code, events)
            out.append((sql, code, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check('SELECT oid,typname,typelem,typinput FROM pg_type '
                  'WHERE oid IN (22,30,1006,1013) ORDER BY oid')
            check('CREATE TABLE catalog_vectors (id int, a int2vector, b int2vector[], '
                  'c oidvector, d oidvector[])')
            values = []
            for ty, oid, array_oid, limits in TYPES:
                check(f'SELECT NULL::{ty}, {ty}in(NULL), NULL::{ty}[]')
                for value in ['', '  ', '\t\n', '\t2', '  +01  -0  ', limits, *VALID[ty]]:
                    text = literal(value)
                    check(f'SELECT {text}::{ty}, {ty}in({text})')
                for code, cases in [
                    ('22P02', ['1,2', '1_2', 'NULL', '{1,2}', '-', '1.0', *INVALID[ty]]),
                    ('22003', ['9999999999999999999999999', *OVERFLOW[ty]]),
                ]:
                    for value in cases:
                        check(f'SELECT {literal(value)}::{ty}', code)
                        check(f'SELECT {ty}in({literal(value)})', code)
                    bad_array = text_array(['1 2', cases[0]])
                    check(f'SELECT {literal(bad_array)}::{ty}[]', code)
                array = text_array([limits, '', None, '  +01  -0  '])
                for name, type_oid, value in [(ty, oid, limits), (ty + '[]', array_oid, array)]:
                    sql = f'SELECT $1::{name} AS value'
                    out.append((sql, _conversation(client, sql, type_oid, value.encode(), 0, 0)))
                    values.append(literal(value))
            check(f"INSERT INTO catalog_vectors VALUES (1,{','.join(values)}),"
                  "(2,'','{}','','{}'),(3,NULL,NULL,NULL,NULL)")
        check('SELECT * FROM catalog_vectors ORDER BY id')
        check('SELECT a[-1],a[0],a[1],a[2],c[0],c[1],c[2],c[99] FROM catalog_vectors ORDER BY id')
        check('SELECT a[NULL], c[id-1] FROM catalog_vectors ORDER BY id')
        check("SELECT ('-32768 32767'::int2vector)[1], ('4294967295'::oidvector)[0]")
        check("SELECT ('1 2'::int2vector)[2147483647], ('1 2'::oidvector)[-1]")
        check("SELECT ('1 2'::int2vector)[0] = 1, ('2 9'::oidvector)[1] = 9::oid")
        for d in (-1, 0, 1, 2):
            check(f"SELECT array_length(a,{d}),array_length(c,{d}) FROM catalog_vectors ORDER BY id")
            check(f"SELECT array_lower(a,{d}),array_upper(a,{d}),array_lower(c,{d}),"
                  f"array_upper(c,{d}) FROM catalog_vectors ORDER BY id")
        check("SELECT array_dims(a),array_dims(c) FROM catalog_vectors ORDER BY id")
        for a in ("'{}'::int[]", "NULL::int[]", "'[-1:0][3:4]={{1,2},{3,4}}'::int[]"):
            check(f"SELECT array_dims({a}),array_lower({a},1),array_upper({a},2),"
                  f"array_lower({a},NULL),array_upper({a},0)")
        check("SELECT array_dims(proargtypes),array_lower(proargtypes,1),array_upper(proargtypes,1) "
              "FROM pg_proc WHERE oid IN (747,2091,2092) ORDER BY oid")
        check("SELECT c[array_length(c,1)-1] FROM catalog_vectors ORDER BY id")
        check("SELECT '23 25 701'::oidvector::regtype[], ''::oidvector::regtype[], NULL::oidvector::regtype[]")
        check("SELECT proargtypes::regtype[],proargtypes[array_length(proargtypes,1)-1] "
              "FROM pg_proc WHERE oid IN (23,42,750) ORDER BY oid")
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--reference-only', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='squeal-catalog-vectors-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        layouts = [] if args.reference_only else ['append', 'preallocated']
        for layout in layouts:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
    print(json.dumps(dict(observations=len(expected), layouts=len(layouts), upstream_pass_credit=0)))


if __name__ == '__main__':
    main()
