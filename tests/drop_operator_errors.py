"""Check DROP OPERATOR syntax, signature resolution and catalog changes."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code is None:
                results.append((sql, frames(events)))
            else:
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, tuple(error.get(k) for k in ('C','M','P','H','D'))))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/errors.sql'
        cases = [s for s in source.read_text().splitlines() if s.startswith('drop operator')]
        codes = ['42601'] * 7 + ['42883','42601','42601','42704','42704','42601']
        for sql, code in zip(cases, codes, strict=True):
            check(sql, code)

        for signature in [
            '', '=== (NONE)', '=== (NONE,NONE)', '=== (int,NONE)',
            '=== (double precision)', '=== (numeric(10,2))', '=== (bad, )',
            '=== (int, xx, int)', '=== (int', '=== (int, int',
            '+ (int)', '- (int)', '=== (nope[])', 'public.=== (int4)',
        ]:
            check("DROP OPERATOR " + signature, '42601')
        for signature in [
            '=== (NONE,int)', '=== (text[], int)', 'public.=== (int,int)',
            '=== (int, pg_catalog.int4)', '=== (numeric(10,2),int)', '=== (point, int)',
        ]:
            check("DROP OPERATOR " + signature, '42883')
        check("DROP OPERATOR = (missing[], int)", '42704')
        check("DROP OPERATOR = (pg_catalog.missing[][], int)", '42704')
        check("DROP OPERATOR % (missing, NONE)", '42704')
        check("DROP OPERATOR = (unknown_a, unknown_b)", '42704')
        check("DROP OPERATOR === (int, missing_schema.nope)", '3F000')

        check("CREATE OPERATOR #@# (LEFTARG=int, RIGHTARG=int, FUNCTION=int4pl)")
        check("DROP OPERATOR #@# (integer)", '42601')
        check("DROP OPERATOR #@# (int, missing_ty)", '42704')
        check("DROP OPERATOR #@# (int, text)", '42883')
        check("SELECT 3 #@# 4")
        check("DROP OPERATOR public.#@# (integer, pg_catalog.int4)")
        check("DROP OPERATOR #@# (int4,int4)", '42883')
        check("CREATE OPERATOR @! (RIGHTARG=int8, FUNCTION=factorial)")
        check("DROP OPERATOR @! (NONE, bigint)")
        check("DROP OPERATOR @! (NONE, bigint)", '42883')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'operator signature checks matched PostgreSQL')
