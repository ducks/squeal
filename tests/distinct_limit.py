"""Compare single-valued DISTINCT plans and fallback results."""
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

        compare("CREATE TABLE probes (k integer, v integer)")
        compare("INSERT INTO probes VALUES (2,1),(1,2),(1,9),(1,9),(NULL,8)")
        check("DISTINCT k FROM probes WHERE k = 1")
        check("DISTINCT k,1,2,3 FROM probes WHERE k = 1")
        check("DISTINCT k FROM probes WHERE k = 8")
        check("DISTINCT k FROM probes WHERE k = 1 AND v <> 2")
        compare("SELECT DISTINCT k,v FROM probes WHERE k = 1 ORDER BY k,v")
        compare("SELECT DISTINCT k FROM probes WHERE k = 1 OR v = 1 ORDER BY k")
        compare("SELECT DISTINCT k FROM probes WHERE k = 1 OFFSET 1")
        compare("SELECT DISTINCT k FROM probes WHERE k = 1 LIMIT 0")
        compare("SELECT DISTINCT k,v FROM probes WHERE k = 1 AND v = 9")
        compare("SELECT DISTINCT k FROM probes WHERE k IS NULL")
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
