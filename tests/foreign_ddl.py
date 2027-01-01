"""Compare local foreign metadata to PostgreSQL without a network handler."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            diagnostics = [tuple(e['fields'].get(k) for k in 'CMDH')
                           for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, fields if not code else [], rows(events), diagnostics,
                            [e['command'] for e in events if e['tag'] == 'C']))

        wrapper = 'CREATE FOREIGN DATA WRAPPER local_wrapper'
        server = 'CREATE SERVER external_source FOREIGN DATA WRAPPER local_wrapper'
        table = 'CREATE FOREIGN TABLE inventory (id int, note text) SERVER external_source'
        metadata = ("SELECT relname, relkind, relnatts, relfilenode FROM pg_class "
                    "WHERE relname='inventory'")
        if not restart:
            check(server, '42704')
            check(table, '42704')
            check("BEGIN")
            check(wrapper)
            check("SAVEPOINT before_server")
            check(server)
            check(table)
            check(metadata)
            check("ROLLBACK TO before_server")
            check(metadata)
            check("ROLLBACK")
            check(metadata)
            check(wrapper)
            check(server)
            check(table)
        check(wrapper, '42710')
        check(server, '42710')
        check(table, '42P07')
        check(metadata)
        check("SELECT attname,attnum,atttypid FROM pg_attribute WHERE "
              "attrelid='inventory'::regclass AND attnum > 0 ORDER BY attnum")
        check("SELECT * FROM inventory", '55000')
        check("INSERT INTO inventory VALUES (1,'a')", '55000')
        check("DROP TABLE inventory", '42809')
        check("DROP SERVER external_source", '2BP01')
        check("DROP FOREIGN DATA WRAPPER local_wrapper", '2BP01')
        check("BEGIN")
        check("DROP FOREIGN TABLE inventory")
        check("DROP SERVER external_source")
        check("DROP FOREIGN DATA WRAPPER local_wrapper")
        check(metadata)
        check("COMMIT" if restart else "ROLLBACK")
        check(metadata)
        if restart:
            check("CREATE TABLE inventory(id integer)")
            check("DROP TABLE inventory")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-foreign-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                db = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(db.port, restart))
                finally:
                    db.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
            print(layout, len(expected), 'foreign DDL observations matched PostgreSQL')
