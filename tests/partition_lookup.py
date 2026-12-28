"""Compare partition lookups and set operations with PostgreSQL."""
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

        check("CREATE TABLE roots (a int)")
        check("CREATE TABLE branches (b int) INHERITS (roots)")
        check("CREATE INDEX roots_idx ON roots (a)")
        for arg in ["'roots'", "'branches'::regclass", "'roots_idx'", "'pg_class'", "NULL", "0::oid", "999999::regclass"]:
            check(f"SELECT pg_catalog.pg_partition_ancestors({arg})")
            check(f"SELECT * FROM pg_partition_ancestors({arg})")
        check("SELECT * FROM pg_catalog.pg_partition_ancestors('roots') AS p(r)")
        check("SELECT pg_partition_ancestors('missing_rel')", "42P01")
        check("SELECT pg_partition_ancestors(false)", "42883")
        check("SELECT pg_partition_ancestors('roots') UNION ALL VALUES ('roots'::regclass)")
        check("SELECT relname FROM pg_class WHERE oid IN "
              "(SELECT pg_catalog.pg_partition_ancestors('roots') "
              "UNION ALL VALUES ('roots'::pg_catalog.regclass))")
        check("SELECT 'roots'::regclass IN (SELECT oid FROM pg_class)")
        check("SELECT 3 UNION ALL VALUES (2),(1) ORDER BY 1")
        check("SELECT 3,4 UNION VALUES (1,2),(3,4) ORDER BY 1")
        check("SELECT 3 UNION ALL VALUES (1,2)", "42601")
        check("SELECT v FROM (VALUES (1),(2)) t(v) ORDER BY v")
        sql = "SELECT pg_partition_ancestors($1) UNION ALL VALUES ('roots'::regclass)"
        record("parse", client.named_parse(sql, "ancestor"))
        record("describe", client.named_describe("ancestor"))
        for arg in [b"roots", b"branches", None]:
            record("bind", client.named_bind("ancestor", values=(arg,)))
            record("execute", client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-partition-lookup-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'partition lookup observations matched PostgreSQL')


if __name__ == '__main__':
    main()
