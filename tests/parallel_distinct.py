"""Compare parallel DISTINCT plans and fallback results."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def compare(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for event in events if event['tag'] == 'T' for c in event['columns']]
            tags = [event['command'] for event in events if event['tag'] == 'C']
            results.append((sql, columns, rows(events), tags))

        def check(body):
            compare('EXPLAIN (COSTS OFF) SELECT ' + body)
            compare('SELECT ' + body)

        compare("CREATE TABLE probes (k integer)")
        compare("INSERT INTO probes SELECT i%4 FROM generate_series(1,9996) AS i")
        compare("INSERT INTO probes VALUES (NULL),(-10),(NULL),(-10)")
        compare("ANALYZE probes")
        compare("SET parallel_tuple_cost=0")
        compare("SET parallel_setup_cost=0")
        compare("SET min_parallel_table_scan_size=0")
        compare("SET max_parallel_workers_per_gather=2")
        check("DISTINCT k FROM probes")
        compare("SELECT DISTINCT k FROM probes ORDER BY k DESC")
        compare("RESET parallel_tuple_cost")
        check("DISTINCT k FROM probes WHERE k = 2")
        check("DISTINCT k FROM probes WHERE k = 100")
        compare("SELECT DISTINCT k FROM probes WHERE k = -10")
        compare("SELECT DISTINCT k FROM probes WHERE k=1 OR k=3 ORDER BY k")
        compare("SET max_parallel_workers_per_gather=0")
        compare("SELECT DISTINCT k FROM probes ORDER BY k")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-distinct-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'DISTINCT plans and results matched PostgreSQL')
