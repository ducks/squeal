"""Compare temp_namespace with PostgreSQL."""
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

        check("SELECT pg_my_temp_schema()")
        check("BEGIN")
        check("CREATE TEMP TABLE short_lived(x int)")
        check("ROLLBACK")
        check("SELECT pg_my_temp_schema()")
        check("CREATE TEMP TABLE scoped(i int)")
        def current():
            events=query(client,"SELECT pg_my_temp_schema(),pg_my_temp_schema()::regnamespace")
            assert error_code(events) is None,events
            [[oid,name]]=rows(events)
            assert int(oid)>0 and name.startswith("pg_temp_") and name[8:].isdigit(),events
            return oid,name
        oid,name=current()
        check("SELECT relnamespace=pg_my_temp_schema() FROM pg_class WHERE relname='scoped'")
        check("SELECT nspname::text=pg_my_temp_schema()::regnamespace::text FROM pg_namespace WHERE oid=pg_my_temp_schema()")
        check("DROP TABLE scoped")
        assert current()==(oid,name)
        check("CREATE TEMP TABLE again(i int)")
        assert current()==(oid,name)
        # Constant input fails during execution on Squeal, before description
        # on PostgreSQL. Verify the lookup failure independently of timing.
        assert error_code(query(client, "SELECT 'pg_temp'::regnamespace"))=="3F000"
        named=query(client,f"SELECT pg_my_temp_schema()='{name}'::regnamespace::oid")
        assert rows(named)==[["t"]],named
        with closing(NamedClient(port)) as other:
            assert rows(query(other,"SELECT pg_my_temp_schema()"))==[['0']]
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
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
        print(len(expected), 'temp_namespace observations matched PostgreSQL')


if __name__ == '__main__':
    main()
