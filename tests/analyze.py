"""ANALYZE records row estimates and observed column null fractions."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


ESTIMATE = "SELECT reltuples FROM pg_class WHERE relname = 'samples'"
COLUMNS = ("SELECT schemaname, tablename, attname, inherited, null_frac FROM pg_catalog.pg_stats "
           "WHERE tablename = 'samples' ORDER BY attname")


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check('CREATE TABLE samples (id integer, label text)')
        check("INSERT INTO samples VALUES (1,'one'),(2,NULL),(NULL,NULL),(4,NULL)")
        check(ESTIMATE)
        check(COLUMNS)
        check('VACUUM samples')
        check(ESTIMATE)
        check(COLUMNS)
        check('VACUUM ANALYZE public.samples')
        check(ESTIMATE)
        check(COLUMNS)
        check('BEGIN')
        check("INSERT INTO samples VALUES (5,'five')")
        check('ANALYSE samples')
        check(ESTIMATE)
        check(COLUMNS)
        check('ROLLBACK')
        check(ESTIMATE)
        check(COLUMNS)
        check('DELETE FROM samples WHERE id = 1')
        check('VACUUM samples')
        check(ESTIMATE)
        check(COLUMNS)
        check('ANALYZE samples')
        check(ESTIMATE)
        check(COLUMNS)
        check('ANALYZE unknown_relation', '42P01')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-analyze-') as temp:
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
                for sql, result, _ in expected[-3:-1]:
                    assert rows(query(client, sql)) == result
        finally:
            db.kill()
        print(len(expected), 'statistics observations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
