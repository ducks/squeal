"""Compare index-backed DISTINCT plans and fallback results."""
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
            values = rows(events)
            if sql == 'SELECT DISTINCT v,k FROM probes ORDER BY v':
                # Only v is ordered. Compare the sequence of v and every pair.
                values = ([v for v, _ in values], sorted(values))
            results.append((sql, columns, values, tags))

        def check(body):
            compare('EXPLAIN (COSTS OFF) SELECT ' + body)
            compare('SELECT ' + body)

        compare("CREATE TABLE probes (k integer, v integer)")
        compare("INSERT INTO probes SELECT i%7,i%11 FROM generate_series(1,1000) AS i")
        compare("CREATE INDEX probes_k_v ON probes (k,v)")
        compare("ANALYZE probes")
        compare("SET enable_hashagg TO OFF")
        check("DISTINCT v,k FROM probes")
        check("DISTINCT v,k FROM probes ORDER BY v")
        check("DISTINCT v,k FROM (SELECT * FROM probes ORDER BY k) p")
        compare("SELECT DISTINCT v,k FROM probes ORDER BY v DESC,k")
        compare("SELECT DISTINCT v,k FROM probes WHERE v=1 ORDER BY k")
        compare("SELECT DISTINCT v,k FROM probes ORDER BY v,k LIMIT 5")
        compare("DROP INDEX probes_k_v")
        compare("CREATE INDEX probes_k ON probes(k)")
        compare("SET enable_seqscan = off")
        check("DISTINCT k,v FROM probes")
        compare("SELECT DISTINCT k,v FROM probes ORDER BY k,v")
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
