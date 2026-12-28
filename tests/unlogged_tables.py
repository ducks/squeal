"""Compare unlogged tables with PostgreSQL."""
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

        check("CREATE UNLOGGED TABLE scratch(id serial, n int)")
        check("CREATE INDEX scratch_n ON scratch(n)")
        check("INSERT INTO scratch(n) VALUES (1),(2)")
        check("SELECT * FROM scratch ORDER BY id")
        check("BEGIN")
        check("DELETE FROM scratch WHERE n=1")
        check("ROLLBACK")
        check("SELECT * FROM scratch ORDER BY id")
        check("SELECT relname,relpersistence FROM pg_class WHERE relname IN ('scratch','scratch_n','scratch_id_seq') ORDER BY relname")
        check("CREATE TABLE kept(n int)")
        check("INSERT INTO kept VALUES (9)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-unlogged-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, interval in [('append', 100), ('preallocated', 1)]:
            root = base / layout
            server = Server(root, base, layout=layout, checkpoint=interval)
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
                        ("SELECT count(*) FROM scratch", [["0"]]),
                        ("SELECT * FROM kept", [["9"]]),
                        ("SELECT relpersistence FROM pg_class WHERE relname='scratch_n'", [["u"]]),
                        ("INSERT INTO scratch(n) VALUES(7)", []),
                        ("SELECT id FROM scratch WHERE n=7", [["1"]]),
                    ]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == result, (sql, events)
            finally:
                server.kill()
        print(len(expected), 'unlogged tables observations matched PostgreSQL')


if __name__ == '__main__':
    main()
