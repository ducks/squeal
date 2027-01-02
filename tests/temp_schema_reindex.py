"""Compare temp_schema_reindex with PostgreSQL."""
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

        check("CREATE TEMP TABLE holdings(i int,label text) ON COMMIT PRESERVE ROWS")
        check("INSERT INTO holdings VALUES(1,'yes'),(2,'no')")
        check("CREATE INDEX holdings_ix ON holdings(label)")
        check("CREATE TEMP TABLE moving(i int,label text) ON COMMIT DELETE ROWS")
        check("INSERT INTO moving VALUES(3,'other')")
        check("CREATE INDEX moving_ix ON moving(label)")
        identities = "SELECT oid,relfilenode FROM pg_class WHERE relname IN ('holdings_ix','moving_ix') ORDER BY relname"
        def snapshot():
            events=query(client,identities)
            assert error_code(events) is None and len(rows(events))==2, events
            return rows(events)
        def compare(before):
            after=snapshot()
            results.append(tuple((a==b,c==d) for (a,c),(b,d) in zip(before,after,strict=True)))
            return after
        previous=snapshot()
        [[schema]] = rows(query(client,"SELECT pg_my_temp_schema()::regnamespace"))
        for concurrent in ("","CONCURRENTLY "):
            events = query(client,f"REINDEX SCHEMA {concurrent}{schema}")
            assert error_code(events) is None,events
            previous=compare(previous)
        check("SELECT * FROM holdings ORDER BY i")
        check("SELECT * FROM moving")
        check("BEGIN")
        events=query(client,f"REINDEX SCHEMA {schema}")
        assert error_code(events)=="25001",events
        check("ROLLBACK")
        compare(previous)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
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
        print(len(expected), 'temp_schema_reindex observations matched PostgreSQL')


if __name__ == '__main__':
    main()
