"""Compare built-in procedure signatures with PostgreSQL."""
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

        fields = ("oid, proname, pronamespace, prorettype, pronargs, prosrc, provolatile, "
                  "proisstrict, prosecdef, proparallel, prokind, proretset, proleakproof, proargtypes")
        check(f"SELECT {fields} FROM pg_catalog.pg_proc WHERE pronamespace=11 AND proname IN "
              "('abs','booleq','boolne','pg_input_is_valid','pg_input_error_info','pg_get_expr',"
              "'pg_table_is_visible','pg_type_is_visible','pg_partition_ancestors','enum_first','enum_last','enum_range') "
              "ORDER BY oid")
        check("SELECT oid, proname, proargtypes::text, prorettype::regtype::text FROM pg_proc "
              "WHERE oid IN (60,84,6210,6211) ORDER BY oid")
        check("SELECT abs(-1::int2),abs(-2),abs(-3::bigint),abs(-4::float4),"
              "abs(-5::float8),abs(-6::numeric)")
        check("SELECT proname, proargtypes, pronamespace FROM pg_proc "
              "WHERE (proname, pronamespace) > ('abs', 0) "
              "ORDER BY proname, proargtypes, pronamespace LIMIT 1")
        check("SELECT proname, proargtypes, pronamespace FROM pg_proc "
              "WHERE (proname, pronamespace) < ('abs', 1_000_000) "
              "ORDER BY proname DESC, proargtypes DESC, pronamespace DESC LIMIT 1")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-builtin-signatures-') as temp:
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
        print(len(expected), 'procedure signature queries matched PostgreSQL')


if __name__ == '__main__':
    main()
