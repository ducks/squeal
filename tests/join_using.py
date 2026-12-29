"""Probe JOIN USING against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42703']
            results.append((sql, fields, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('CREATE TABLE a (x integer, k integer, j integer)')
        check('CREATE TABLE b (j integer, y integer, k integer)')
        check('INSERT INTO a VALUES (0,1,2),(1,2,3),(2,NULL,4)')
        check('INSERT INTO b VALUES (2,7,1),(3,8,1),(4,9,NULL)')
        check('SELECT * FROM a JOIN b USING (j,k) ORDER BY x')
        check('SELECT * FROM a LEFT JOIN b USING (k,j) ORDER BY x')
        check('SELECT k,a.k,b.k FROM a LEFT JOIN b USING (k) ORDER BY x,y')
        check('SELECT l.*,r.* FROM a l JOIN b r USING (k) ORDER BY y')
        check('SELECT k FROM a JOIN b USING (k) WHERE k=1 ORDER BY k')
        check('SELECT * FROM a JOIN b USING (k,j) JOIN a c USING (k,j)')
        check('SELECT j FROM a JOIN b USING (k)', '42702')
        check('SELECT * FROM a JOIN b USING (x)', '42703')
        check('SELECT * FROM a JOIN b USING (y)', '42703')
        check('SELECT * FROM a JOIN b USING (k,k)', '42701')
        check('SELECT * FROM a JOIN a c ON a.k=c.k JOIN b USING (k)', '42702')
        check("SELECT * FROM a NATURAL JOIN b ORDER BY x")
        check("SELECT * FROM a NATURAL LEFT OUTER JOIN b ORDER BY x")
        check("SELECT k,a.k,b.k FROM a NATURAL LEFT JOIN b ORDER BY x")
        check("SELECT * FROM a NATURAL INNER JOIN b NATURAL JOIN a c")
        check("SELECT * FROM a JOIN a c ON a.k=c.k NATURAL JOIN b", '42702')
        check("CREATE TABLE no_shared (z int)")
        check("SELECT * FROM a NATURAL LEFT JOIN no_shared ORDER BY x")
        check("INSERT INTO no_shared VALUES (4),(5)")
        check("SELECT * FROM a NATURAL JOIN no_shared ORDER BY x,z")
        check("CREATE TABLE numrange_test(nr numrange)")
        check("CREATE TABLE numrange_test2(nr numrange)")
        check("INSERT INTO numrange_test VALUES ('empty'), ('(,5)'), ('[1.1,2.2)'), (NULL)")
        check("INSERT INTO numrange_test2 VALUES ('empty'), ('(,5)'), ('[1.1,2.2)'), ('[1.1,2.2)'), (NULL)")
        check("select * from numrange_test natural join numrange_test2 order by nr;")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-using-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'JOIN USING observations matched PostgreSQL')


if __name__ == '__main__':
    main()
