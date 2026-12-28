"""Compare ALTER COLUMN nullability with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE pred_parent (a int)")
        check("CREATE TABLE pred_child () INHERITS (pred_parent)")
        meta = ("SELECT conname, conislocal, coninhcount, connoinherit FROM pg_constraint "
                "WHERE conrelid IN ('pred_parent'::regclass, 'pred_child'::regclass) ORDER BY conrelid")
        check("ALTER TABLE ONLY pred_parent ALTER a SET NOT NULL")
        check(meta)
        check("INSERT INTO pred_child VALUES(NULL)")
        check("INSERT INTO pred_parent VALUES(NULL)", "23502")
        check("ALTER TABLE pred_parent ALTER a DROP NOT NULL")
        check("ALTER TABLE pred_child ALTER a SET NOT NULL", "23502")
        check("ALTER TABLE pred_parent ALTER a SET NOT NULL", "23502")
        check(meta)
        check("DELETE FROM pred_child")
        check("BEGIN")
        check("ALTER TABLE pred_parent ALTER a SET NOT NULL")
        check(meta)
        check("ROLLBACK")
        check(meta)
        check("ALTER TABLE pred_child ALTER COLUMN a SET NOT NULL")
        check(meta)
        check("INSERT INTO pred_parent VALUES(NULL)")
        check("INSERT INTO pred_child VALUES(NULL)", "23502")
        check("DROP TABLE pred_parent, pred_child")
        check("CREATE TABLE k (a int PRIMARY KEY)")
        check("ALTER TABLE k ALTER a DROP NOT NULL", "42P16")
        check("ALTER TABLE k ALTER b SET NOT NULL", "42703")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-alter-null-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'ALTER COLUMN observations matched PostgreSQL')


if __name__ == '__main__':
    main()
