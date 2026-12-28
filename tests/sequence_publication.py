"""Compare sequence publication with PostgreSQL."""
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

        check("CREATE TABLE batch(id serial, n int PRIMARY KEY, other bigserial)")
        check("INSERT INTO batch(n) SELECT i FROM generate_series(1,4000) i")
        check("SELECT count(*),max(id),max(other) FROM batch")
        check("BEGIN")
        check("INSERT INTO batch(n) VALUES (4001),(4002)")
        check("ROLLBACK")
        check("INSERT INTO batch(n) VALUES (4003),(1)", "23505")
        check("SELECT currval('batch_id_seq')")
        check("SELECT currval('batch_other_seq')")
        check("SELECT count(*) FROM batch")
        check("BEGIN")
        check("CREATE TABLE transient(id serial, n int)")
        check("INSERT INTO transient(n) VALUES (1),(2)")
        check("ROLLBACK")
        check("SELECT * FROM transient", "42P01")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-publication-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout in ('append','preallocated'):
            root = base / layout
            server = Server(root, base, layout=layout, checkpoint=100)
            try:
                actual = observe(server.port)
            finally:
                server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            server = Server(root, base, layout=layout)
            try:
                with closing(NamedClient(server.port)) as client:
                    for sql, result in [
                        ("SELECT count(*) FROM batch", [["4000"]]),
                        ("SELECT nextval('batch_id_seq')", [["4005"]]),
                        ("SELECT nextval('batch_other_seq')", [["4005"]]),
                    ]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == result, (sql, events)
            finally:
                server.kill()
        print(len(expected), 'sequence publication observations matched PostgreSQL')


if __name__ == '__main__':
    main()
