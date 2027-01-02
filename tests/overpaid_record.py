"""Compare the overpaid export against PostgreSQL's regression module."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference

MODULE = ROOT / '.cache/reference/build/src/test/regress/regress.so'


def observe(port,restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), code))

        if not restart:
            check("CREATE TABLE people (id int, location point)")
            check("CREATE TABLE wages (manager name, salary int) INHERITS (people)")
            check("CREATE TABLE bonuses (salary int, id int)")
            check("INSERT INTO wages VALUES(1,'(2,3)','Ann',699),(2,NULL,'Sam',700),(3,NULL,NULL,NULL)")
            check("INSERT INTO bonuses VALUES (1,7),(800,6)")
            check(f"CREATE FUNCTION overpaid(wages) RETURNS bool AS '{MODULE}' LANGUAGE C STRICT")
            check(f"CREATE FUNCTION high(bonuses) RETURNS bool AS '{MODULE}', 'overpaid' LANGUAGE C STRICT")
        check("SELECT id,overpaid(wages.*) FROM wages ORDER BY id")
        check("SELECT id,high(bonuses.*) FROM bonuses ORDER BY id")
        if restart:
            check("DROP FUNCTION high(bonuses)")
            check("DROP FUNCTION overpaid(wages)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-regress-module-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port,True)
        finally:
            pg.kill()
        actual=[]
        for restart in (False,True):
            server = Server(base / 'store', base, extra=['--regress-module', str(MODULE)])
            try:
                actual.extend(observe(server.port,restart))
            finally:
                server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'salary observations matched PostgreSQL')


if __name__ == '__main__':
    main()
