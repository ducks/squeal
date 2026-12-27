"""Polymorphic SQL parameters must agree and preserve result types."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


IDENTITY = "SELECT echo_typed(12),echo_typed('abc'::text),echo_typed(true)"
PAIR = "SELECT first_value_typed(NULL, 42), first_value_typed('x','y'::text)"


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M'] if code == '42804' else None)
                      for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check("SELECT typname, typtype FROM pg_type WHERE oid=2283")
        check("CREATE FUNCTION echo_typed(anyelement) RETURNS anyelement AS 'SELECT $1' LANGUAGE SQL")
        check("CREATE FUNCTION first_value_typed(a anyelement, b anyelement) RETURNS anyelement AS 'SELECT coalesce(a,b)' LANGUAGE SQL")
        check("SELECT echo_typed(NULL::int), echo_typed(56::bigint), echo_typed('abc'::bytea)")
        check("SELECT echo_typed(NULL)", '42804')
        check("SELECT echo_typed('unknown')", '42804')
        check("SELECT echo_typed(ROW(5, 'xyz'::text)), echo_typed(ROW(NULL::int, true))")
        check("SELECT first_value_typed(1, true)", '42883')
        check("CREATE FUNCTION no_input() RETURNS anyelement AS 'SELECT 1' LANGUAGE SQL", '42P13')
        check("CREATE FUNCTION incr(anyelement) RETURNS anyelement AS 'SELECT $1 + 1' LANGUAGE SQL")
        check("SELECT incr(8), incr(14::bigint)")
        check("CREATE FUNCTION echo_nested(anyelement) RETURNS anyelement AS 'SELECT echo_typed($1)' LANGUAGE SQL")
        check("SELECT echo_nested(false), echo_nested(5)")
        check("CREATE OR REPLACE FUNCTION echo_typed(anyelement) RETURNS anyelement AS 'SELECT NOT $1' LANGUAGE SQL")
        check("SELECT echo_nested(true)")
        check("CREATE OR REPLACE FUNCTION echo_typed(anyelement) RETURNS anyelement AS 'SELECT $1' LANGUAGE SQL")
        check("CREATE FUNCTION untyped(anyelement) RETURNS anyelement AS 'SELECT NULL' LANGUAGE SQL")
        check("SELECT untyped(true)", '42P13')
        check("SELECT untyped('hello'::text)")
        check(IDENTITY)
        check(PAIR)
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-poly-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        db = Server(base / 'native', base)
        try:
            with closing(NamedClient(db.port)) as client:
                for sql, result, _ in expected[-2:]:
                    assert rows(query(client, sql)) == result
        finally:
            db.kill()
        print(len(expected), 'polymorphic observations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
