"""Compare aggregate over DISTINCT plans and fallback results."""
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

        def check(keys):
            body = f'SELECT count(*) FROM (SELECT DISTINCT {keys} FROM probes) sub'
            compare('EXPLAIN (VERBOSE, COSTS OFF) ' + body)
            compare(body)

        compare("CREATE TABLE probes (k integer,v integer)")
        check("k,v,k")
        compare("INSERT INTO probes VALUES(1,2),(1,2),(2,1),(NULL,3),(NULL,3),(NULL,NULL)")
        check("k,v,k")
        check("v,k,v")
        check("v,v")
        compare('SET enable_hashagg=off')
        compare('SELECT count(*) FROM (SELECT DISTINCT k,v,k FROM probes) sub')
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
