"""Compare ordered_set with PostgreSQL."""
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

        check("CREATE TABLE ord(a int, b text, c uuid)")
        multi = ("SELECT percentile_disc(0.25) WITHIN GROUP (ORDER BY a), "
                 "percentile_disc(0.99) WITHIN GROUP (ORDER BY a), "
                 "percentile_disc(0.4) WITHIN GROUP (ORDER BY b), "
                 "percentile_disc(0.5) WITHIN GROUP (ORDER BY c), "
                 "rank('2', 'abc') WITHIN GROUP (ORDER BY a,b) FROM ord")
        check(multi)
        check("INSERT INTO ord VALUES (1,'d',NULL),(2,'abc','00000000-0000-0000-0000-000000000000'),(2,'a',NULL),(NULL,'c',NULL),(3,NULL,NULL)")
        check(multi)
        check("SELECT rank('00000000-0000-0000-0000-000000000000','2','2') WITHIN GROUP (ORDER BY c,a,a::text) FROM ord")
        check("SELECT rank(NULL) WITHIN GROUP (ORDER BY a),rank('2') WITHIN GROUP (ORDER BY a) FROM ord")
        check("SELECT percentile_disc(0) WITHIN GROUP (ORDER BY a), percentile_disc(1) WITHIN GROUP (ORDER BY a), percentile_disc(NULL) WITHIN GROUP (ORDER BY a) FROM ord")
        check("SELECT percentile_disc(0.5) WITHIN GROUP (ORDER BY a) FILTER (WHERE a > 2) FROM ord")
        check("SELECT percentile_disc(1.5) WITHIN GROUP (ORDER BY b) FROM ord", "22003")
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
        print(len(expected), 'ordered_set observations matched PostgreSQL')


if __name__ == '__main__':
    main()
