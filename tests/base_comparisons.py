"""Compare non-strict base-type routines, replacements and nested calls."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def calls():
    for a in ('null', '0', '1'):
        for b in ('null', '0', '1'):
            args = f'({a}::myint, {b}::myint)'
            yield f'SELECT myinteq{args}, myintne{args}, sql_ne{args}'
    yield 'SELECT safe_div(0), safe_div(null), safe_div(3)'


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql'
    sql = source.read_text()
    setup = sql[sql.index('create type myint;'):sql.index('create function myinteq')]
    for statement in setup.split(';'):
        if statement.strip() and 'myinthash' not in statement:
            yield statement.strip()
    eq, ne, replace, coalesce = re.findall(
        r'create (?:or replace )?function myint(?:eq|ne)\(.*?\$\$ language plpgsql immutable;',
        sql, re.S)
    yield eq
    yield ne
    yield """CREATE FUNCTION sql_ne(myint, myint) RETURNS bool LANGUAGE SQL
        AS $$ SELECT NOT myinteq($1, $2) $$"""
    yield """CREATE FUNCTION safe_div(n int) RETURNS int LANGUAGE plpgsql AS $$
        BEGIN
            IF n = 0 THEN RETURN 0;
            ELSIF n IS NULL THEN RETURN -1;
            ELSE RETURN 12 / n; END IF;
        END; $$"""
    yield from calls()
    yield 'BEGIN'
    yield replace
    yield from calls()
    yield 'ROLLBACK'
    yield from calls()
    yield coalesce
    yield from calls()


def observe(port, queries):
    with closing(NamedClient(port)) as client:
        for sql in queries:
            events = query(client, sql)
            assert not error_code(events), (sql, events[:3])
            yield sql, rows(events)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='base-comparisons-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, [*statements(), *calls()]))
        finally:
            pg.kill()
        actual = []
        for queries in (statements(), calls()):
            sq = Server(root / 'native', root)
            try:
                actual.extend(observe(sq.port, queries))
            finally:
                sq.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'base comparison statements matched PostgreSQL including restart')
