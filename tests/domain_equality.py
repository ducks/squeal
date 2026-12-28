"""Compare domain equality with PostgreSQL."""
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

        check("CREATE DOMAIN title AS text")
        check("CREATE FUNCTION same_length(title,title) RETURNS boolean LANGUAGE sql "
              "AS 'SELECT length($1::text) = length($2::text)'")
        check("BEGIN")
        check("CREATE OPERATOR = (LEFTARG=title,RIGHTARG=title,FUNCTION=same_length)")
        for other in ["'bob'", "'a'", "NULL"]:
            check(f"SELECT 'cat'::title = {other}::title AS eq")
            check(f"SELECT CASE 'cat'::title WHEN {other}::title THEN 1 ELSE 0 END AS res")
            check(f"SELECT NULLIF('cat'::title,{other}::title)::text AS n")
        check("DROP FUNCTION same_length(title,title)", "2BP01")
        check("ROLLBACK")
        check("SELECT 'cat'::title = 'bob'::title AS eq")
        check("CREATE OPERATOR = (PROCEDURE=same_length,LEFTARG=title,RIGHTARG=title)")
        check("DROP OPERATOR = (title,title)")
        check("DROP FUNCTION same_length(title,title)")
        check("DROP DOMAIN title")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-domain-equality-') as temp:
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
        print(len(expected), 'domain equality observations matched PostgreSQL')


if __name__ == '__main__':
    main()
