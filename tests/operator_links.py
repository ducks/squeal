"""Compare operator links with PostgreSQL."""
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

        check("SELECT oid,oprname,oprcom,oprnegate FROM pg_operator WHERE oid >= 410 AND oid <= 415 ORDER BY oid")
        check("CREATE OPERATOR ## (function=int8eq,leftarg=int8,rightarg=int8,commutator = ##)")
        check("CREATE OPERATOR #! (procedure=int8ne,leftarg=int8,rightarg=int8,negator = ##,commutator = #!)")
        links = ("SELECT oprname, oprcom = oid AS self_link, oprnegate <> 0 AS inverse "
                 "FROM pg_operator WHERE oprname IN ('##','#!') AND oprleft=20 AND oprright=20 ORDER BY oprname")
        check(links)
        check("BEGIN")
        check("DROP OPERATOR #!(bigint,bigint)")
        check(links)
        check("ROLLBACK")
        check(links)
        check("DROP OPERATOR ##(bigint,bigint)")
        check(links)
        check("DROP OPERATOR #!(bigint,bigint)")
        check(links)
        check("DROP OPERATOR #!(bigint,bigint)", '42883')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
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
        print(len(expected), 'operator links observations matched PostgreSQL')


if __name__ == '__main__':
    main()
