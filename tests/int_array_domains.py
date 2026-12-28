"""Compare integer array domains with PostgreSQL."""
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

        check("BEGIN")
        check("CREATE DOMAIN int_list AS int[]")
        check("SELECT typname,typtype,typbasetype,typcollation FROM pg_type "
              "WHERE typname IN ('int_list','_int_list') ORDER BY typname")
        check("SELECT ARRAY[1,2]::int_list AS v, NULL::int_list AS n")
        check("SELECT '{1,NULL,2}'::int_list::int[] AS data")
        check("SELECT ARRAY[1,2]::int_list = ARRAY[1,2]::int_list AS eq")
        check("ROLLBACK")
        check("SELECT typname FROM pg_type WHERE typname='int_list'")
        check("CREATE DOMAIN int_list AS integer[]")
        check("DROP DOMAIN int_list")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-int-domain-') as temp:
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
        print(len(expected), 'integer array domain observations matched PostgreSQL')


if __name__ == '__main__':
    main()
