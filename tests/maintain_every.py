"""Compare temporary inheritance, role-aware ANALYZE and transaction cleanup."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        def inspect(name):
            check(f"""SELECT relname,relpersistence,reltuples,relhassubclass,relhasindex
                     FROM pg_class WHERE oid='{name}'::regclass""")

        check('CREATE ROLE maintainer')
        check('CREATE TABLE other_table (b integer)')
        check('INSERT INTO other_table VALUES (1),(2)')
        check('SET ROLE missing_name','22023')
        check('SET ROLE maintainer')
        check('SHOW role')
        check('BEGIN')
        check('RESET ROLE')
        check('SHOW role')
        check('ROLLBACK')
        check('SHOW role')
        check('CREATE TEMP TABLE spare ()')
        check('CREATE TEMP TABLE ancestor () ON COMMIT DELETE ROWS')
        check('CREATE TEMP TABLE child () INHERITS (ancestor)')
        check('ANALYZE ancestor')
        inspect('ancestor')
        check('DROP TABLE child')
        inspect('ancestor')
        check('CREATE TEMP TABLE transient (i int) ON COMMIT DELETE ROWS')
        check('CREATE INDEX ON transient (i)')
        check('INSERT INTO transient VALUES (7)')
        check('SELECT count(*) FROM transient')
        check('BEGIN')
        check('INSERT INTO transient VALUES (8),(9)')
        check('SAVEPOINT s')
        check('INSERT INTO transient VALUES (10)')
        check('ROLLBACK TO s')
        check('SELECT i FROM transient ORDER BY i')
        check('COMMIT')
        check('SELECT count(*) FROM transient')
        check('SET client_min_messages=error')
        check('ANALYZE')
        check('RESET client_min_messages')
        inspect('ancestor')
        inspect('other_table')
        inspect('transient')
        check("SELECT 'pg_temp.ancestor'::regclass::oid = 'ancestor'::regclass::oid")
        check('DROP TABLE ancestor, spare, transient')
        check('RESET ROLE')
        check('SHOW role')
        check('ANALYZE other_table')
        inspect('other_table')
        check('DROP TABLE other_table')
        check('DROP ROLE maintainer')
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-maintain-') as tmp:
        base = Path(tmp)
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
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'maintenance observations matched PostgreSQL')


if __name__ == '__main__':
    main()
