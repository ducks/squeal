"""Compare routine DISTINCT plans and fallback results."""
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

        compare("CREATE TABLE probes (k int, v text)")
        compare("CREATE INDEX probes_k ON probes(k)")
        compare("INSERT INTO probes SELECT i%4, repeat('a',100) FROM generate_series(1,5000) AS i")
        compare("VACUUM ANALYZE probes")
        compare("SET parallel_setup_cost=0")
        compare("SET parallel_tuple_cost=0")
        compare("SET min_parallel_table_scan_size=0")
        compare("SET max_parallel_workers_per_gather=2")
        for safety in ('UNSAFE', 'SAFE'):
            compare("CREATE OR REPLACE FUNCTION echo_number(a int) RETURNS int AS "
                    "$$ BEGIN RETURN a; END; $$ LANGUAGE plpgsql PARALLEL " + safety)
            check("DISTINCT echo_number(42) FROM probes")
        compare("TRUNCATE probes")
        compare("SELECT DISTINCT echo_number(42) FROM probes")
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
