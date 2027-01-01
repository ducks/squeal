"""Compare reentrant statistics notices, rollback and restart with PostgreSQL."""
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
                         e['fields'].get('H'), e['fields'].get('D'), e['fields'].get('W'))
                        for e in events if e['tag'] in ('N', 'E')]
            # PostgreSQL may send a RowDescription before an execution error.
            records.append((sql, fields if code is None else None, rows(events), messages))

        if not restart:
            check("CREATE SCHEMA warehouse")
        for table, ddl, state in [
            ('inventory', 'ALTER TABLE warehouse.inventory ALTER COLUMN item TYPE int4range USING int4range(4,9)', '55006'),
            ('stock', 'DROP DOMAIN warehouse.stock_key CASCADE', '42703')
        ]:
            if not restart:
                check(f"CREATE TABLE warehouse.{table}(item uuid)")
                check(f"""CREATE FUNCTION warehouse.check_{table}(uuid) RETURNS boolean
LANGUAGE plpgsql AS $$
BEGIN
    {ddl};
    RETURN true;
END;
$$""")
                check(f"CREATE DOMAIN warehouse.{table}_key AS uuid "
                      f"CHECK (warehouse.check_{table}(VALUE))")
                check(f"ALTER TABLE warehouse.{table} ALTER COLUMN item TYPE warehouse.{table}_key")
            prefix = ("SELECT pg_restore_attribute_stats('schemaname','warehouse',"
                      f"'relname','{table}','attname','item','inherited',false,")
            value = "'{abcdefab-1234-1234-1234-000000000001}'::text"
            check("BEGIN")
            check("SAVEPOINT before_import")
            check(prefix + "'most_common_vals'," + value + ",'most_common_freqs','{1}'::real[])", state)
            check("ROLLBACK TO before_import")
            check(f"SELECT count(*) FROM pg_statistic WHERE starelid='warehouse.{table}'::regclass")
            check(f"SELECT count(*) FROM pg_attribute WHERE attrelid='warehouse.{table}'::regclass "
                  "AND attname='item' AND NOT attisdropped")
            check("COMMIT")
            check("SET client_min_messages = warning")
            check(prefix + "'histogram_bounds'," + value + ")", state)
            check("RESET client_min_messages")
            check(f"SELECT count(*) FROM pg_statistic WHERE starelid='warehouse.{table}'::regclass")
        if restart:
            check("DROP SCHEMA warehouse CASCADE")
    return records
if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-reentrant-stats-') as tmp:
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
        print(len(expected), 'reentrant statistics comparisons per WAL layout matched PostgreSQL')
