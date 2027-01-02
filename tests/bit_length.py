"""Check bit lengths and immutable index expressions."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            columns = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events), details))

        check("SELECT bit_length('é雪'), bit_length(''), bit_length(NULL)")
        check(r"SELECT bit_length('\x00abff'::bytea), bit_length(B'101')")
        check("SELECT bit_length('a'::varchar), bit_length(B'01101'::varbit)")
        check("SELECT 1810::regproc, 1811::regproc, 1812::regproc")
        check("BEGIN")
        check("CREATE TEMP TABLE measured(v text) ON COMMIT DELETE ROWS")
        check("CREATE INDEX ON measured(bit_length(''))")
        check("CREATE UNIQUE INDEX size_idx ON measured(v) WHERE bit_length(v) = 16")
        check("INSERT INTO measured VALUES ('é'),('雪'),(NULL)")
        check("SELECT v, bit_length(v) FROM measured ORDER BY bit_length(v)")
        check("COMMIT")
        check("BEGIN")
        check("INSERT INTO measured VALUES ('xy')")
        check("INSERT INTO measured VALUES ('xy')", "23505")
        check("ROLLBACK")
        check("SELECT * FROM measured")
        check("DROP TABLE measured")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'bit length observations matched PostgreSQL')
