"""Compare aggregate DDL failures against the PostgreSQL 18.7 server."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


CASES = [
    "create aggregate newavg2 (sfunc = int4pl, basetype = int4, stype = int4, "
    "finalfunc = int2um, initcond = '0');",
    "create aggregate newcnt1 (sfunc = int4inc, stype = int4, initcond = '0');",
    'drop aggregate;',
    'drop aggregate newcnt1;',
    'drop aggregate 314159 (int);',
    'drop aggregate newcnt (nonesuch);',
    'drop aggregate nonesuch (int4);',
    'drop aggregate newcnt (float4);',
    'DROP AGGREGATE absent (*);',
    'DROP AGGREGATE public.absent (integer, double precision, bool);',
    'DROP AGGREGATE absent (color);',
    'DROP AGGREGATE abs(int);',
    'DROP AGGREGATE combine(int, int);',
    'CREATE AGGREGATE test (sfunc = int4pl, basetype = int);',
    'CREATE AGGREGATE test (stype = int, basetype = int);',
    'CREATE AGGREGATE test (stype = int, basetype = missing, sfunc = combine);',
    'CREATE AGGREGATE test (stype = int, basetype = int, sfunc = int4eq);',
    'CREATE AGGREGATE test (stype = int, basetype = int, sfunc = public.int4pl);',
    'CREATE AGGREGATE test (stype = int, basetype = text, sfunc = combine);',
    'CREATE AGGREGATE test (stype = int, basetype = int, sfunc = public.combine, finalfunc = missing);',
    'CREATE AGGREGATE test (stype = int2, basetype = int2, sfunc = pg_catalog.int2pl, finalfunc = missing);',
    "CREATE AGGREGATE test (stype = int, basetype = 'ANY', sfunc = missing);",
]


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        for sql in ["CREATE TYPE color AS ENUM ('red', 'blue')",
                    "CREATE FUNCTION combine(int, int) RETURNS int LANGUAGE SQL AS 'SELECT $1 + $2'"]:
            events = query(client, sql)
            assert error_code(events) is None, events
        for sql in CASES:
            events = query(client, sql)
            assert error_code(events), (sql, events)
            fields = next(e['fields'] for e in events if e['tag'] == 'E')
            results.append((sql, fields['C'], fields['M'], fields.get('P')))
        for declaration, signature in [
            ('(stype = int, basetype = int, sfunc = combine, finalfunc = abs)', '(int)'),
            ('(stype = int2, basetype = int2, sfunc = int2pl, finalfunc = int2um)', '(int2)'),
            ('(int) (stype = int, sfunc = int4pl)', '(int)'),
            ("(*) (stype = int, sfunc = int4inc, initcond = '0')", '(*)'),
        ]:
            for sql in ["CREATE AGGREGATE test " + declaration, "DROP AGGREGATE test" + signature]:
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
        events = query(client, "DROP AGGREGATE IF EXISTS test(int)")
        assert error_code(events) is None, events
        assert any(e["tag"] == "N" for e in events), events
        if native:
            for sql in [
                'DROP AGGREGATE sum(int)',
            ]:
                events = query(client, sql)
                assert error_code(events) == '0A000', (sql, events)
            assert error_code(query(client, 'DROP AGGREGATE test(int)')) == '42883'
            assert error_code(query(client, 'SELECT combine(1, 2)')) is None
            assert error_code(query(client, 'SELECT sum(1)')) is None
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-aggregate-ddl-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        differences = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not differences, differences
        print(f'{len(actual)} aggregate DDL errors matched PostgreSQL')
