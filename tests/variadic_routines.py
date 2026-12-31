"""Compare polymorphic and concrete variadic SQL routines to PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c["name"], c["oid"]) for e in events if e["tag"] == "T"
                      for c in e["columns"]]
            results.append((sql, rows(events), fields, code))

        check("""CREATE FUNCTION low_bound(anyelement, VARIADIC anyarray)
              RETURNS anyelement LANGUAGE sql AS
              'SELECT least($1, min($2[k])) FROM generate_subscripts($2,1) AS seq(k)'""")
        check("""CREATE FUNCTION common_low(anycompatible, VARIADIC anycompatiblearray)
              RETURNS anycompatible LANGUAGE sql AS
              'SELECT least($1, min($2[i])) FROM generate_subscripts($2,1) g(i)'""")
        check("""CREATE FUNCTION high_bound(IN initial int, VARIADIC items int[])
              RETURNS int LANGUAGE sql AS
              'SELECT greatest(initial,max(items[slot])) FROM generate_subscripts(items,1) slot'""")
        check("SELECT low_bound(9, 3, 4, 6), low_bound(-1, 2)")
        check("SELECT low_bound('zoe'::text, 'alpha', 'beta')")
        check("SELECT low_bound(8, NULL, 5), low_bound(NULL::int,NULL)")
        check("SELECT low_bound(8, VARIADIC ARRAY[NULL, 5, 11])")
        check("SELECT low_bound(8, VARIADIC ARRAY[]::int[])")
        check("SELECT low_bound(8, VARIADIC NULL::int[])")
        check("SELECT low_bound(4, VARIADIC '[5:7]={8,3,1}'::int[])")
        check("SELECT common_low(4::smallint, 9, 2::bigint)")
        check("SELECT common_low('zzz', 'ccc', 'aaa')")
        check("SELECT high_bound(1, 2, 3, 4), high_bound(9, NULL)")
        check("SELECT common_low(4::bigint, VARIADIC ARRAY[1::bigint,NULL])")
        check("SELECT low_bound(i, 2, 1) FROM generate_series(-3, 4) i ORDER BY 1")
        check("CREATE FUNCTION high_bound(integer, integer) RETURNS int LANGUAGE sql AS 'SELECT $1+$2'")
        check("SELECT high_bound(3,4), high_bound(3,VARIADIC ARRAY[4])")
        check("SELECT low_bound(8, 3::bigint)", "42883")
        check("SELECT low_bound(8)", "42883")
        check("SELECT low_bound('x', 'y')", "42804")
        check("SELECT proname, provariadic, proargmodes, proallargtypes FROM pg_proc WHERE proname IN ('low_bound','common_low','high_bound') ORDER BY 1,2")
        check("CREATE FUNCTION bad_var(VARIADIC integer) RETURNS integer AS 'SELECT 1' LANGUAGE SQL", "42P13")
        check("DROP FUNCTION low_bound(anyelement, anyarray)")
        check("SELECT low_bound(3,2)", "42883")
    return results


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        native = Server(base / 'native', base)
        try:
            actual = observe(native.port)
        finally:
            native.kill()
        restarted = Server(base / 'native', base)
        try:
            with closing(NamedClient(restarted.port)) as client:
                for sql, rowset, _, _ in expected:
                    if sql.startswith(("SELECT common_low", "SELECT high_bound(3,4)")):
                        events = query(client, sql)
                        assert error_code(events) is None and rows(events) == rowset, (sql, events)
        finally:
            restarted.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'variadic observations matched PostgreSQL')


if __name__ == '__main__':
    main()
