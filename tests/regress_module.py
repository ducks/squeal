"""Compare the Rust regression exports against PostgreSQL's regression module."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference

MODULE = ROOT / '.cache/reference/build/src/test/regress/regress.so'


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), code))

        check(f"LOAD '{MODULE}'")
        check(f"LOAD '{MODULE}'")
        for name, args, output, symbol in [
            ('bc', 'oid,oid', 'bool', 'binary_coercible'),
            ('ident', 'anyelement', 'anyelement', 'expanded_record_identity'),
            ('info', 'anyelement', 'text', 'expanded_record_info'),
            ('fieldval', 'anyelement,int', 'text', 'expanded_record_field_text'),
        ]:
            check(f"CREATE FUNCTION {name}({args}) RETURNS {output} "
                  f"LANGUAGE C STRICT AS '{MODULE}', '{symbol}'")
        for a, b in [(23, 26), (26, 23), (23, 23), (16, 23), (1043, 25),
                     (25, 1042), (1042, 25), (24, 2202), (23, 2283), ('NULL', 23)]:
            check(f"SELECT bc({a}, {b})")
        record = "row(123, 'a,b'::text, NULL::int)"
        check(f"SELECT ident({record})")
        check(f"SELECT info({record})")
        for pos in range(5):
            check(f"SELECT fieldval({record}, {pos})", "XX000" if pos in (0, 4) else None)
        check(f"CREATE FUNCTION missing(int) RETURNS int LANGUAGE C AS '{MODULE}', 'absent'", '42883')
        check("SELECT missing(3)", '42883')
        check("DROP FUNCTION bc(oid,oid)")
        check("SELECT bc(23,23)", "42883")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-regress-module-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base, extra=['--regress-module', str(MODULE)])
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'regression module observations matched PostgreSQL')


if __name__ == '__main__':
    main()
