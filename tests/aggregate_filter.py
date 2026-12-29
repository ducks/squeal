"""Compare per-aggregate FILTER predicates with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("CREATE TABLE readings (x int, ok bool)")
            check("INSERT INTO readings VALUES (0,false),(1,true),(1,true),(2,NULL),(NULL,true)")
        check("SELECT count(*), count(*) FILTER (WHERE ok),count(*) FILTER (WHERE NOT ok) FROM readings")
        check("SELECT count(x) FILTER (WHERE ok),count(distinct x) FILTER (WHERE ok) FROM readings")
        check("SELECT ok, count(*) FILTER (WHERE x IS NOT NULL) FROM readings GROUP BY ok ORDER BY ok")
        check("SELECT sum(12/x) FILTER (WHERE ok), min(x) FILTER (WHERE false) FROM readings")
        check("SELECT count(*) FILTER (WHERE NULL) FROM readings")
        check("SELECT count(*) FILTER (WHERE x=1) > 0 FROM readings")
        check("SELECT array_agg(x ORDER BY x) FILTER (WHERE ok) FROM readings")
        check("SELECT count(*) FILTER (WHERE x) FROM readings", "42804")
        check("SELECT count(*) FILTER (WHERE missing) FROM readings", "42703")
        check("SELECT count(*) FILTER (WHERE error IS NOT NULL) FROM pg_ident_file_mappings")
        check("SELECT count(*) FILTER (WHERE error IS NOT NULL) FROM pg_hba_file_rules")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-aggregate-filter-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'aggregate filter observations matched PostgreSQL')


if __name__ == '__main__':
    main()
