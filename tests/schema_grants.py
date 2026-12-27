"""PUBLIC schema grants across rollback, repeated changes and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


PUBLIC = "SELECT has_schema_privilege('public','public','usage'), has_schema_privilege('public','public','create')"
CUSTOM = "SELECT has_schema_privilege('public','demo','usage'), has_schema_privilege('public','demo','create')"


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check(PUBLIC)
        check('BEGIN')
        check('GRANT ALL ON SCHEMA public TO public')
        check(PUBLIC)
        check('ROLLBACK')
        check(PUBLIC)
        check('CREATE SCHEMA demo')
        check(CUSTOM)
        check('GRANT USAGE, CREATE ON SCHEMA demo TO PUBLIC')
        check(CUSTOM)
        check('REVOKE USAGE ON SCHEMA demo FROM PUBLIC')
        check(CUSTOM)
        check("SELECT has_schema_privilege('public','demo','usage, create')")
        check("SELECT has_schema_privilege('public','demo','create with grant option')")
        check("SELECT has_schema_privilege(NULL,'demo','create')")
        check("SELECT has_schema_privilege('public','missing','usage')", '3F000')
        check("SELECT has_schema_privilege('public','demo','bad')", '22023')
        check("GRANT ALL ON SCHEMA absent TO PUBLIC", '3F000')
        check('REVOKE ALL PRIVILEGES ON SCHEMA demo FROM PUBLIC')
        check('GRANT USAGE ON SCHEMA demo TO PUBLIC')
        check('GRANT CREATE ON SCHEMA public TO PUBLIC')
        check('GRANT CREATE ON SCHEMA public TO PUBLIC')
        check(CUSTOM)
        check(PUBLIC)
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-grant-') as temp:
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
        print(len(expected), 'schema grant observations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
