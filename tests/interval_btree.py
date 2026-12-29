"""Compare interval btree scans before and after recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            types = [(c['name'], c['oid'], c['modifier']) for e in events
                     if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, types, rows(events), code))

        check("SET enable_seqscan TO false")
        check("SET enable_bitmapscan TO false")
        if not restart:
            check("CREATE TABLE spans (id integer, duration interval)")
            check("INSERT INTO spans VALUES (1,'2147483647 days 2147483647 months'),"
                  "(2,'-2147483648 days -2147483648 months'),(3,NULL),(4,'30 days'),"
                  "(5,'1 month'),(6,'-infinity'),(7,'infinity')")
            check("CREATE INDEX ON spans USING btree (duration)")
            check("INSERT INTO spans VALUES (8,'12 hours'),(9,'-1 day'),(10,'00:00')")
            check("BEGIN")
            check("UPDATE spans SET duration = '1 year' WHERE id=2")
            check("SELECT duration FROM spans ORDER BY duration")
            check("ROLLBACK")
            check("DELETE FROM spans WHERE id=10")
            check("UPDATE spans SET duration = '-2 days' WHERE id=9")
        check("SELECT indclass FROM pg_index WHERE indrelid='spans'::regclass")
        for direction in ('', ' DESC'):
            stmt = "SELECT duration FROM spans s ORDER BY duration" + direction
            check("EXPLAIN (COSTS OFF) " + stmt)
            check(stmt)
        for op in ('=', '>', '>=', '<', '<='):
            for key in ('1 month', '0', 'infinity', '-infinity', '2147483647 days'):
                for cols in ('duration', 'duration, id'):
                    check(f"SELECT {cols} FROM spans WHERE duration {op} interval '{key}' ORDER BY duration")
        check("SET enable_indexonlyscan TO false")
        check("EXPLAIN (COSTS OFF) SELECT duration FROM spans ORDER BY duration")
        check("SELECT duration FROM spans ORDER BY duration")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-interval-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'interval index observations matched PostgreSQL')
