"""Compare empty scoped column conversions with the pinned PostgreSQL cluster."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            results.append((sql, code, rows(events),
                            [e['command'] for e in events if e['tag'] == 'C']))

        def inspect(table):
            check("SELECT attname,atttypid::regtype FROM pg_attribute "
                  f"WHERE attrelid='{table}'::regclass AND attnum>0 ORDER BY attnum")

        if not restart:
            check("CREATE SCHEMA garden")
            check("CREATE TABLE plants(id int)")
            check("CREATE TABLE garden.plants(id int)")
            check("CREATE DOMAIN garden.label AS int")
            check("CREATE DOMAIN label AS int")
            check("SELECT pg_restore_attribute_stats('schemaname','garden','relname','plants',"
                  "'attname','id','inherited',false,'null_frac',0.25::real)")
            stats = ("SELECT count(*) FROM pg_statistic "
                     "WHERE starelid='garden.plants'::regclass")
            check(stats)
            check("BEGIN")
            check("ALTER TABLE garden.plants ALTER COLUMN id TYPE garden.label")
            inspect('garden.plants')
            check(stats)
            check("ROLLBACK")
            check(stats)
            inspect('garden.plants')
            check("ALTER TABLE garden.plants ALTER COLUMN id TYPE garden.label")
            check("DROP DOMAIN garden.label", "2BP01")
            check("DROP DOMAIN label")
            check("INSERT INTO garden.plants VALUES (7)")
            check("CREATE TABLE garden.ranges(id uuid, start_at int)")
            alter = "ALTER TABLE garden.ranges ALTER COLUMN id TYPE int4range USING "
            check(alter + "int4range(missing,2)", "42703")
            check(alter + "start_at", "42804")
            inspect('garden.ranges')
            check("BEGIN")
            check(alter + "int4range(start_at,4)")
            inspect('garden.ranges')
            check("ROLLBACK")
            check(alter + "int4range(3,7)")
            check("INSERT INTO garden.ranges VALUES ('[3,6]',2)")
            if native:
                for sql in ("ALTER TABLE garden.plants ALTER id TYPE garden.label",
                            alter + "int4range(1,2)"):
                    assert error_code(query(client, sql)) == '0A000', sql
        inspect('plants')
        inspect('garden.plants')
        inspect('garden.ranges')
        check("SELECT id FROM garden.plants")
        check("SELECT * FROM garden.ranges")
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
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'column conversion observations matched PostgreSQL')
