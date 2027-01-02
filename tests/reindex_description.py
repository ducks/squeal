"""Compare reindex_description with PostgreSQL."""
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
            messages = [(e['fields']['S'], e['fields']['M'], e['fields'].get('H'))
                        for e in events if e['tag'] == 'N']
            results.append((sql, fields, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE labels (c int)")
        check("INSERT INTO labels VALUES (1),(1),(2)")
        check("CREATE UNIQUE INDEX CONCURRENTLY labels_bad ON labels(c)", "23505")
        check("DELETE FROM labels WHERE c = 1")
        check("REINDEX TABLE CONCURRENTLY labels")
        check("CREATE INDEX labels_ok ON labels(c)")
        check("REINDEX TABLE CONCURRENTLY labels")
        check("REINDEX INDEX CONCURRENTLY labels_bad")
        check("REINDEX TABLE CONCURRENTLY labels")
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
        print(len(expected), 'reindex_description observations matched PostgreSQL')


if __name__ == '__main__':
    main()
