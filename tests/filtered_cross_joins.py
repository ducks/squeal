"""Compare one-sided cross join restrictions and general predicate fallbacks."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE coords (p point)"
    yield "INSERT INTO coords VALUES ('(2.5,7)'), ('(-8,-3)'), ('(0,5)'), (NULL)"
    yield "INSERT INTO coords VALUES ('(1,2)'),('(-1,7)'),('(8,6)'),('(11,-4)')"
    for side in ["l","r"]:
        for pred in [f"{side}.p[0] BETWEEN 0 AND 3",f"0 > {side}.p[0]"]:
            sql = f"SELECT l.p, r.p FROM coords l, coords r WHERE {pred}"
            yield sql
            yield sql + " ORDER BY l.p[0],r.p[0]"
    yield "ANALYZE coords"
    yield "SELECT l.p,r.p FROM coords l,coords r WHERE l.p[0] BETWEEN 0 AND 3 ORDER BY l.p[0],r.p[0]"
    yield "SELECT count(*) FROM coords l, coords r WHERE l.p[0] < r.p[0]"
    yield "SELECT count(*) FROM coords l, coords r WHERE l.p[0] < 0 AND r.p[0] > 0"
    yield "CREATE TABLE nums (n int)"
    yield "INSERT INTO nums VALUES (1),(2),(3),(4),(5),(NULL)"
    yield "SELECT l.n,r.n FROM nums l,nums r WHERE l.n BETWEEN 2 AND 3 ORDER BY 1,2"
    yield "SELECT setseed(-0.375)"
    yield "SELECT count(*) FROM nums l,nums r WHERE random() < 0.5"
    yield "SELECT random()"


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
            assert not code, (sql, events)
            results.append((sql, rows(events), code, errors))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-geometry-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        diff = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not diff, (len(diff), diff[:5])
        print(len(actual), 'cross join observations matched PostgreSQL')
