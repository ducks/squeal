"""Compare rank peer groups and ordered spatial scans."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields if not code else [], rows(events), code))


        check("CREATE TABLE sites (id int, p polygon, b box)")
        check('''INSERT INTO sites VALUES
                 (2,'((0,0),(1,0),(0,1))','(0,0),(1,1)'),
                 (2,'((0,0),(1,0),(0,1))','(0,0),(1,1)'),
                 (4,'((2,0),(3,0),(2,2))','(2,2),(3,1)'),
                 (NULL,NULL,NULL),(NULL,NULL,NULL)''')
        check('SELECT rank() OVER (ORDER BY id), id FROM sites')
        check('SELECT rank() OVER (ORDER BY id DESC NULLS FIRST) n FROM sites')
        check('SELECT rank() OVER (ORDER BY id + 2) n, id + 2 FROM sites ORDER BY n DESC')
        check('CREATE INDEX poly_tree ON sites USING spgist (p)')
        check('CREATE INDEX box_tree ON sites USING spgist (b)')
        check('SET enable_bitmapscan=off')
        for indexed in (False,True):
            check(f'SET enable_seqscan={not indexed}')
            check(f'SET enable_indexscan={indexed}')
            for col, pred in [('p', "polygon '((-5,-5),(10,-5),(-5,10))'"),
                              ('b', "box '(-5,-5),(10,10)'")]:
                expr = f"{col} <-> point '(0,0)'"
                sql = f'SELECT rank() OVER (ORDER BY {expr}) n, {expr} dist, id FROM sites'
                check(sql)
                check(sql + f' WHERE {col} <@ {pred}')
                if indexed:
                    check('EXPLAIN (COSTS OFF) ' + sql + f' WHERE {col} <@ {pred}')
        check("CREATE TEMP TABLE ranked AS SELECT rank() OVER (ORDER BY id) n, id FROM sites")
        check("SELECT * FROM ranked ORDER BY n")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-rank-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'rank observations matched PostgreSQL')


if __name__ == '__main__':
    main()
