"""In-place tablespace membership and drop dependencies across restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


PLACEMENT = ("SELECT relname,spcname FROM pg_class c JOIN pg_tablespace s "
             "ON s.oid=c.reltablespace WHERE relname='ts_target'")
READ = 'SELECT * FROM ts_target'


def observe(port, restart=None):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check('SHOW allow_in_place_tablespaces')
        create = "CREATE TABLESPACE temp_test LOCATION ''"
        check(create, '42P17')
        check('SET allow_in_place_tablespaces = true')
        check('SHOW allow_in_place_tablespaces')
        check('BEGIN')
        check(create, '25001')
        check('ROLLBACK')
        check(create)
        check(create, '42710')
        check('RESET allow_in_place_tablespaces')
        check('SHOW allow_in_place_tablespaces')
        check('CREATE TABLE ts_target(i integer) TABLESPACE temp_test')
        check('DROP TABLESPACE temp_test', '55000')
        check('CREATE TABLE missing_ts(i integer) TABLESPACE missing_ts', '42704')
        check('INSERT INTO ts_target VALUES (123)')
        check(PLACEMENT)
        check(READ)
        if restart is not None:
            return records
        check('DROP TABLE ts_target')
        check('DROP TABLESPACE temp_test')
        check('DROP TABLESPACE temp_test', '42704')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-space-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, restart=True)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            with closing(NamedClient(db.port)) as client:
                for sql, result, _ in expected[-5:-3]:
                    events = query(client, sql)
                    assert error_code(events) is None and rows(events) == result
                for sql, _, _ in expected[-3:]:
                    events = query(client, sql)
                    errors = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'E']
                    actual.append((sql, rows(events), errors))
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'tablespace observations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
