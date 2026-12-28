"""Compare maintenance routine notices and values with PostgreSQL."""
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
            notices = [e["fields"]["M"] for e in events if e["tag"] == "N"]
            results.append((sql, fields if not code else [], rows(events), code, notices))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE SCHEMA reports")
        check("SET search_path TO reports")
        check("""CREATE FUNCTION plus_one(int) RETURNS int IMMUTABLE LANGUAGE plpgsql AS $$
                 BEGIN
                 RAISE NOTICE 'active path %', current_setting('search_path');
                 RETURN $1+1;
                 END;
                 $$""")
        check("CREATE TABLE scores(n int)")
        check("INSERT INTO scores VALUES (1),(4)")
        check("SELECT plus_one(n) FROM scores ORDER BY n")
        check("CREATE MATERIALIZED VIEW projected AS SELECT plus_one(n) FROM scores")
        check("SELECT * FROM projected ORDER BY plus_one")
        check("INSERT INTO scores VALUES (7)")
        check("RESET search_path")
        check("REFRESH MATERIALIZED VIEW reports.projected")
        check("SELECT * FROM reports.projected ORDER BY plus_one")
        check("SHOW search_path")
        check("DROP FUNCTION reports.plus_one(integer)", "2BP01")
        check("DROP SCHEMA reports CASCADE")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-routine-maintenance-') as temp:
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
        print(len(expected), 'routine maintenance observations matched PostgreSQL')


if __name__ == '__main__':
    main()
