"""Compare supported collation identities, type joins and wire data against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, type_oids):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for event in events if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events)))

        check("SELECT * FROM pg_catalog.pg_collation WHERE oid IN (100,950,951) ORDER BY oid")
        check("SELECT 'pg_catalog.pg_collation'::regclass::oid, '3456'::regclass::text")
        check("SELECT oid, relname, relnamespace, relkind FROM pg_class WHERE oid = 3456")

        def check_types():
            # The catalog can grow beyond the parser's 128-value IN limit.
            for start in range(0, len(type_oids), 128):
                batch = ','.join(type_oids[start:start + 128])
                check("SELECT t.oid, t.typname, t.typcollation, c.collname FROM pg_type t "
                      "LEFT JOIN pg_collation c ON t.typcollation = c.oid "
                      f"WHERE t.oid IN ({batch}) ORDER BY t.oid")

        check_types()
        check("CREATE TYPE mood AS ENUM ('ok')")
        check("SELECT typname, typcollation FROM pg_type "
              "WHERE typname IN ('text','mood','name') ORDER BY typname")
        check_types()

        # Expression projections allow exact frames without table-origin differences.
        sql = ("SELECT COALESCE(c.collname, NULL) AS n, COALESCE(t.typcollation, NULL) AS id "
               "FROM pg_type t JOIN pg_collation c ON t.typcollation = c.oid WHERE t.oid = $1")
        for fmt in (0, 1):
            for oid in (b'19', b'25', b'23'):
                events = []
                for step in (lambda: client.parse(sql, [26]), lambda: client.describe('S'),
                             lambda: client.bind([oid], [], [fmt]), lambda: client.describe('P'),
                             client.execute, client.sync):
                    events.extend(step())
                    assert error_code(events) is None, (sql, events)
                results.append((sql, oid, fmt, frames(events)))
    return results


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-collation-') as tmp:
        base = Path(tmp)
        server = Server(base / 'store', base)
        try:
            with closing(Client(server.port)) as client:
                inventory = rows(query(client, 'SELECT oid FROM pg_type ORDER BY oid'))
                assert inventory, 'empty local type inventory'
                type_oids = [oid for oid, in inventory]
            actual = observe(server.port, type_oids)
        finally:
            server.kill()
        pg = reference(base)
        try:
            expected = observe(pg.port, type_oids)
        finally:
            pg.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
    print(len(actual), 'collation comparisons covering', len(inventory), 'built-in type rows')


if __name__ == '__main__':
    qualify()
