"""Compare stored subqueries through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        if not restarted:
            check("CREATE TABLE view_first(i int)")
            check("CREATE TABLE view_second(k int)")
            check("INSERT INTO view_first VALUES (1),(2),(3)")
            check("INSERT INTO view_second VALUES (3),(2),(null)")
            check("CREATE VIEW view_union AS SELECT i FROM view_first UNION SELECT k FROM view_second")
            check("CREATE VIEW view_members AS SELECT * FROM view_first WHERE i IN (SELECT k FROM view_second)")
            check("CREATE VIEW view_scalar AS SELECT i, (SELECT k FROM view_second ORDER BY k LIMIT 1) "
                  "AS first_value FROM view_first")
            check("CREATE VIEW view_derived AS SELECT * FROM (SELECT * FROM view_members) q")
            check("CREATE VIEW view_nested AS SELECT i IN (SELECT k FROM view_second WHERE "
                  "k IN (SELECT i FROM view_first)) AS flag FROM view_first")
        for view in ('view_members','view_scalar','view_derived','view_nested','view_union'):
            check(f"SELECT * FROM {view} ORDER BY 1")
            check("BEGIN")
            check(f"LOCK TABLE {view} IN EXCLUSIVE MODE")
            check("SELECT relname FROM pg_locks l, pg_class c WHERE l.relation=c.oid "
                  "AND mode='ExclusiveLock' AND relname LIKE 'view_%' ORDER BY relname")
            check("ROLLBACK")
        check("DROP TABLE view_second", "2BP01")
        if not restarted:
            check("INSERT INTO view_second VALUES (1)")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-view-subqueries-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'view subquery observations matched PostgreSQL')


if __name__ == '__main__':
    main()
