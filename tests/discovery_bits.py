"""Compare bit-string input, casts and storage to PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import copy, error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    out = []
    with closing(Client(port)) as client:
        def check(sql, expected=None, payload=None):
            events = query(client, sql) if payload is None else copy(client, sql, payload, chunk=1)
            assert error_code(events) == expected, (sql, events)
            # Constant input errors can precede RowDescription on PostgreSQL.
            if expected:
                out.append((sql, error_code(events)))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                       if event['tag'] == 'T' for c in event['columns']]
            out.append((sql, columns, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("SELECT '101'::bit, 'xA'::bit(6), 'B01'::bit varying, '11'::varbit(1)")
            check("SELECT bit_in('Xfe',0,-1), varbit_in('B',0,-1), bit_in(NULL,0,-1)")
            check("SELECT B'101', X'fe', BIT(3) '1', BIT VARYING '01'")
            check("SELECT 5::bit(3), '1001'::bit(4)::int, (-1)::bit(12)::text")
            check("SELECT '111'::bit(3) = '11'::varbit, '01'::varbit < '1'::varbit")
            check("SELECT oid, typname, typinput FROM pg_type WHERE oid IN (1560,1562) ORDER BY oid")
            check("SELECT '12'::varbit", '22P02')
            check("SELECT 'xz'::bit(4)", '22P02')
            check("SELECT bit_in('101',0,2)", '22026')
            check("SELECT varbit_in('101',0,2)", '22001')
            check("SELECT '11'::bit(0)", '22023')
            check("CREATE TABLE bits (id int, a bit(4), b varbit(8))")
            check("INSERT INTO bits VALUES (1,'1010','11001'), (2,NULL,'')")
            check("INSERT INTO bits VALUES (3,'001','110')", '22026')
            check("INSERT INTO bits VALUES (3,'1010','110111111')", '22001')
            check("bits", payload=b'3\tXb\t01\n')
            check("bits", '22026', b'4\tXc\t10\n5\t100\t01\n')
            for fmt, value in [(0, b'101100101'), (1, bytes.fromhex('00000009b280'))]:
                events = client.parse("SELECT $1::bit(6), $2::varbit", [1560, 1562])
                events += client.describe('S')
                events += client.bind([value, value], [fmt], [fmt])
                events += client.describe('P')
                events += client.execute()
                assert error_code(events) is None, events
                out.append((fmt, frames(events)))
                client.sync()
        check("SELECT id, a, b FROM bits ORDER BY id")
    return out


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-bits-') as tmp:
        base = Path(tmp)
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
            for x, y in zip(expected, actual, strict=True):
                assert x == y, (x, y)
    print(len(expected), 'bit comparisons on both WAL layouts')


if __name__ == '__main__':
    qualify()
