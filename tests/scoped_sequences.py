"""Compare sequence isolation and schema lifecycle against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            messages = [(e['tag'], e['fields']['C'], e['fields']['M'],
                         e['fields'].get('H'), e['fields'].get('D'))
                        for e in events if e['tag'] in ('N', 'E')]
            # PostgreSQL may send a RowDescription before an execution error.
            records.append((sql, fields if code is None else None, rows(events), messages))

        def inspect_default():
            check("SELECT pg_get_expr(adbin,adrelid) FROM pg_attrdef WHERE adrelid='ticket'::regclass")
            check("INSERT INTO ticket DEFAULT VALUES RETURNING id")

        if not restart:
            check("CREATE SCHEMA yard")
            check("CREATE SEQUENCE public.serial_number START 11")
            check("SET search_path TO yard")
            check("SELECT nextval('serial_number')", '42P01')
            check("SET search_path TO public")
            check("CREATE SEQUENCE yard.serial_number START 71")
            check("SELECT nextval('public.serial_number')")
            check("SELECT nextval('yard.serial_number')")
            check("SELECT currval('yard.serial_number'::regclass)")
            check("SELECT 'yard.serial_number'::regclass")
            check("SELECT pg_restore_relation_stats('schemaname','yard','relname','serial_number')", '42809')
            check("SELECT pg_clear_relation_stats('yard','serial_number')", '42809')
            check("SET search_path TO yard,public")
            check("SELECT nextval('serial_number')")
            check("SELECT currval('serial_number'::regclass)")
            check("SET search_path TO public,yard")
            check("SELECT nextval('serial_number')")
            check("SET search_path TO public")
            check("SELECT setval('yard.serial_number',105)")
            check("BEGIN")
            check("DROP SEQUENCE yard.serial_number")
            check("ROLLBACK")
            check("SELECT nextval('yard.serial_number')")
            check("CREATE SEQUENCE yard.extra")
            check("DROP SEQUENCE yard.extra")
            check("CREATE TABLE ticket (id bigint DEFAULT nextval('yard.serial_number'))")
            inspect_default()
        else:
            check("SELECT nextval('yard.serial_number')")
            check("SELECT nextval('public.serial_number')")
            check("ALTER SCHEMA yard RENAME TO depot")
            check("SELECT nextval('depot.serial_number')")
            inspect_default()
            check("DROP TABLE ticket")
            check("BEGIN")
            check("DROP SCHEMA depot CASCADE")
            check("ROLLBACK")
            check("SELECT nextval('depot.serial_number')")
            check("DROP SCHEMA depot CASCADE")
            check("SELECT nextval('public.serial_number')")
            check("CREATE SCHEMA depot")
            check("CREATE SEQUENCE depot.serial_number")
            check("SELECT nextval('depot.serial_number')")
            check("DROP SEQUENCE depot.serial_number")
            check("DROP SCHEMA depot")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-scoped-seq-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
        print(len(expected), 'scoped sequence comparisons per WAL layout matched PostgreSQL')
