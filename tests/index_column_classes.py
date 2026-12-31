"""Compare index operator class vectors with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((sql, code))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check('CREATE TYPE words AS RANGE (subtype=text, collation="C")')
        check("CREATE TABLE shapes (w words, p polygon, c circle)")
        for name, method, column in [('by_word','btree','w'),('by_poly','spgist','p'),
                                     ('by_area','gist','p'),('by_circle','gist','c')]:
            check(f"CREATE INDEX {name} ON shapes USING {method} ({column})")
        check("SELECT indexrelid::regclass, indclass FROM pg_index "
              "WHERE indrelid='shapes'::regclass ORDER BY indexrelid")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-classes-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'class observations matched PostgreSQL')
