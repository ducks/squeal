"""Compare bit-string expressions and defaults to PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    out = []
    with closing(Client(port)) as client:
        def check(sql, expected=None):
            events = query(client, sql)
            assert error_code(events) == expected, (sql, events)
            # Constant input errors can precede RowDescription on PostgreSQL.
            if expected:
                out.append((sql, error_code(events)))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                       if event['tag'] == 'T' for c in event['columns']]
            out.append((sql, columns, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE bit_ops (id int, a bit(4) DEFAULT '1001', b varbit(5) DEFAULT B'0101', c varbit(5) DEFAULT '011')")
            check("INSERT INTO bit_ops (id) VALUES (1)")
            check("INSERT INTO bit_ops VALUES (2,X'a',B'1100',B''),(3,NULL,B'1111',NULL)")
            check("SELECT B'11' & B'1'", '22026')
            check("SELECT B'11' | B'1'", '22026')
            check("SELECT B'11' # B'1'", '22026')
            check("SELECT substring(B'111' FROM -10 FOR -2)", '22011')
            check("SELECT overlay(B'11' PLACING '1' FROM 0)", '22011')
            check("SELECT overlay(B'11' PLACING '1' FROM 2147483647)", '22003')
            check("SELECT get_bit(B'',0)", '2202E')
            check("SELECT set_bit(B'11',-1,0)", '2202E')
            check("SELECT set_bit(B'11',0,2)", '22023')
            check("SELECT B' 01'", '22P02')
        for projection in [
            "'101' || a, a || '10', '1111' & b, b # '1010'",
            "a & b,a | b,a # b, ~a, ~b",
            "a >> -1,b << -3,a >> 4,b << 12,b >> 0",
            "a || c, c || b, length(c), bit_count(a), bit_count(c)",
            "position(B'01' IN b), position(B'' IN c),position(c IN c)",
            "substring(a FROM -1 FOR 4), substring(c FROM 2), substring(b FROM 3 FOR 2147483647)",
            "get_bit(a,0),set_bit(a,2,1),set_bit(b,3,0)",
            "overlay(a placing c from 3),overlay(c placing '10' from 9 for 1)",
            "overlay(b placing '11' from 2 for -2), a << NULL, get_bit(c,NULL)"
        ]:
            check(f"SELECT {projection} FROM bit_ops ORDER BY id")
        check("SELECT pg_get_expr(adbin,adrelid) FROM pg_attrdef WHERE adrelid='bit_ops'::regclass ORDER BY adnum")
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
                    with closing(Client(server.port)) as client:
                        too_long = "SELECT length(B'1'::bit(1048576) || B'0')"
                        assert error_code(query(client, too_long)) == '54000'
                finally:
                    server.kill()
            for x, y in zip(expected, actual, strict=True):
                assert x == y, (x, y)
    print(len(expected), 'bit comparisons on both WAL layouts')


if __name__ == '__main__':
    qualify()
