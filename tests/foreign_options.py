"""Check foreign options."""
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
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE FOREIGN DATA WRAPPER dummy")
            check("CREATE SERVER srv FOREIGN DATA WRAPPER dummy")
            check("CREATE TABLE source(a text CHECK (length(a) > 1))")
            check("CREATE FOREIGN TABLE data(LIKE source INCLUDING CONSTRAINTS) SERVER srv")
            check("CREATE TABLE input(options text[])")
            check("INSERT INTO input VALUES ('{Key=a=b,n=foo,empty=,bare}'),(NULL)")
        check("SELECT ARRAY(SELECT option_name FROM pg_options_to_table(options)) AS keys FROM input")
        check("SELECT ARRAY(SELECT quote_ident(option_name) || '=' || quote_literal(option_value) FROM pg_catalog.pg_options_to_table(options)) AS vals FROM input")
        check("SELECT relchecks FROM pg_class WHERE oid='data'::regclass")
        check("SELECT attfdwoptions FROM pg_attribute WHERE attrelid='data'::regclass AND attnum > 0")
        check("SELECT srvname,array_to_string(ARRAY(SELECT quote_ident(option_name) || ' ' || quote_literal(option_value) FROM pg_catalog.pg_options_to_table(ftoptions)),', ') FROM pg_foreign_table f,pg_foreign_server s WHERE s.oid=f.ftserver")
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
            print(layout, len(actual), 'foreign options observations matched PostgreSQL')
