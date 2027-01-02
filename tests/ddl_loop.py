"""Compare ddl_loop with PostgreSQL."""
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
            notices=[e['fields']['M'] for e in events if e['tag']=='N']
            results.append((sql,fields,rows(events),code,notices))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("""create function log_ids() returns void as $$
              declare k integer;
              begin
                drop table if exists ids cascade;
                create temp table ids as select * from generate_series(7,10) as i;
                create temp view listed as select * from ids;
                for k in select * from listed loop
                    raise notice 'id=%', k;
                end loop;
              end$$ language plpgsql""")
        check("select log_ids()")
        check("select * from listed")
        check("insert into ids values(15)")
        check("begin")
        check("select log_ids()")
        check("select * from listed")
        check("rollback")
        check("select * from listed")
        check("set client_min_messages=warning")
        check("select log_ids()")
        check("select * from listed")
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
        print(len(expected), 'ddl_loop observations matched PostgreSQL')


if __name__ == '__main__':
    main()
