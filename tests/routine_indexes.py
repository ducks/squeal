"""Compare expression index maintenance notices and values with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, recovered=False):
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

        if not recovered:
            check("CREATE SCHEMA reports")
            check("SET search_path TO reports")
            check("""CREATE FUNCTION negate_number(int) RETURNS int IMMUTABLE LANGUAGE plpgsql AS $$
                     BEGIN
                     RAISE NOTICE 'active path %', current_setting('search_path');
                     RETURN -$1;
                     END;
                     $$""")
            check("CREATE TABLE scores(n int)")
            check("INSERT INTO scores VALUES (1),(4)")
            check("SELECT negate_number(n) FROM scores ORDER BY n")
            check("CREATE INDEX by_score ON reports.scores (negate_number(n))")
            check("REINDEX TABLE reports.scores")
            check("ANALYZE reports.scores")
            check("VACUUM FULL reports.scores")
            check("CLUSTER reports.scores USING by_score")
            check("SELECT * FROM reports.scores ORDER BY ctid")
            check("SHOW search_path")
            check("BEGIN")
            check("VACUUM FULL reports.scores", "25001")
            check("ROLLBACK")
            check("RESET search_path")
        else:
            check("SELECT n,ctid FROM reports.scores ORDER BY ctid")
            check("REINDEX TABLE reports.scores")
            check("CLUSTER reports.scores USING by_score")
            check("DROP FUNCTION reports.negate_number(integer)", "2BP01")
            check("DROP SCHEMA reports CASCADE")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-routine-index-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, recovered=True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual += observe(server.port, recovered=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'index maintenance observations matched PostgreSQL')


if __name__ == '__main__':
    main()
