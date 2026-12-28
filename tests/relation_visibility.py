"""Probe relation visibility against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E' and code]
            results.append((sql, fields if code is None else [], rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT 2 OPERATOR(pg_catalog.*) 3 + 4")
        check("SELECT 'alpha' OPERATOR(pg_catalog.!~) '^((al)?pha)$' COLLATE pg_catalog.default")
        check("SELECT pg_table_is_visible(0), pg_table_is_visible(NULL), "
              "pg_table_is_visible('pg_class'::regclass)")
        check("CREATE TABLE probe_one (i integer)")
        check("CREATE TABLE probe_two (i integer)")
        lookup = """SELECT c.oid, n.nspname, c.relname
                    FROM pg_catalog.pg_class c
                    LEFT JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                    WHERE c.relname OPERATOR(pg_catalog.~) '^(probe_.*)$' COLLATE pg_catalog.default
                    AND pg_catalog.pg_table_is_visible(c.oid)
                    ORDER BY 2, 3"""
        for path in ["public", "''", "public"]:
            check(f"SET search_path = {path}")
            check("SELECT pg_table_is_visible('public.probe_one'::regclass)")
            events = query(client, lookup)
            assert error_code(events) is None, events
            results.append((lookup, [r[1:] for r in rows(events)]))
        check("DROP TABLE probe_one")
        check("SELECT pg_table_is_visible(1259::oid)")
        if native:
            assert error_code(query(client, "SELECT 1 OPERATOR(public.+) 2")) == '0A000'
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-relation-visibility-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'relation visibility observations matched PostgreSQL')


if __name__ == '__main__':
    main()
