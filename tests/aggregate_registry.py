"""Compare aggregate DDL, support dependencies, and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            messages = [tuple(e["fields"].get(k) for k in "C")
                        for e in events if e["tag"] in ("E", "N")]
            results.append((sql, rows(events), messages))

        if not restart:
            check("CREATE FUNCTION fold(int,int) RETURNS int LANGUAGE SQL AS 'SELECT $1+$2'")
            check("CREATE AGGREGATE tally(int) (sfunc=fold, stype=int, initcond='1')")
            check("COMMENT ON AGGREGATE tally(int) IS 'counter'")
            check("CREATE AGGREGATE tally(int) (sfunc=fold, stype=int)", "42723")
            check("ALTER AGGREGATE tally(int) RENAME TO count_up")
            check("BEGIN")
            check("DROP AGGREGATE count_up(int)")
            check("ROLLBACK")
        check("SELECT aggfnoid,aggtransfn,aggtranstype::regtype,agginitval FROM pg_aggregate WHERE aggfnoid='count_up'::regproc")
        check("SELECT proname,prokind,pg_get_function_arguments(oid),obj_description(oid,'pg_proc'),pg_function_is_visible(oid) FROM pg_proc WHERE proname='count_up'")
        check("DROP FUNCTION fold(int,int)", "2BP01")
        check("CREATE OR REPLACE AGGREGATE count_up(int) (sfunc=int4_sum,stype=int8)", "42P13")
        if restart:
            check("CREATE OR REPLACE AGGREGATE count_up(int) (sfunc=fold,stype=int,initcond='2')")
            check("SELECT agginitval FROM pg_aggregate WHERE aggfnoid='count_up'::regproc")
            check("DROP FUNCTION fold(int,int) CASCADE")
            check("DROP AGGREGATE count_up(int)", "42883")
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
            print(layout, len(actual), 'aggregate registry observations matched PostgreSQL')
