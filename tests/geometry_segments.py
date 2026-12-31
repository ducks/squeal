"""Check segment and box operations against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE edges (s lseg)"
    yield ("INSERT INTO edges VALUES ('[(0,0),(3,4)]'), ('[(3,4),(0,0)]'), "
           "('[(2,2),(2,2)]'), ('[(0,2),(0,4)]'), ('[(-2,2),(4,2)]'), "
           "('[(1,1),(1,7)]'), ('[(NaN,1),(NaN,3)]'), (NULL)")
    yield "CREATE TABLE rects (b box)"
    yield ("INSERT INTO rects VALUES ('(2,2),(1,1)'), ('(-4,2),(0,0)'), "
           "('(1,1),(1,1)'), ('(3,-3),(-1,2)'), (NULL)")
    for digits in [1, -3]:
        yield f"SET extra_float_digits TO {digits}"
        yield "SELECT s::point, @@ s, @-@ s, length(s), ?| s, ?- s FROM edges"
        yield "SELECT isvertical(s), ishorizontal(s) FROM edges"
        yield "SELECT diagonal(b), bound_box(b,box '(0,0),(6,7)') FROM rects"
        for op in ["=", "<>", "<", ">", "<=", ">=", "?||", "?-|", "?#", "#", "##", "<->"]:
            yield f"SELECT e.s {op} f.s FROM edges e, edges f"
        for op in ["<@", "?#", "##", "<->"]:
            yield f"SELECT s {op} b FROM edges, rects"
        yield "SELECT b <-> s FROM edges, rects"
        for op in ["<^", ">^", "?#", "#", "<->"]:
            yield f"SELECT e.b {op} f.b FROM rects e, rects f"
        for op in ["+", "-", "*", "/"]:
            yield f"SELECT b {op} point '(-3,2)' FROM rects"
        yield "SELECT point '(1.7,-0)'::box, NULL::point::box"
    yield "SELECT lseg '[(1,2),(3,4)]' # point '(1,2)'"
    yield "SELECT box '(1,2),(3,4)' / point '(0,0)'"
    yield "SELECT @-@ lseg '[(1e308,0),(-1e308,0)]'"


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
            assert not code or code in ("22003","22012","42883"), (sql, events)
            columns = [(col['name'], col['oid']) for e in events if e['tag'] == 'T'
                       for col in e['columns']]
            results.append((sql, columns if not code else None, rows(events), code, errors))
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
        print(len(actual), 'segment and box observations matched PostgreSQL')
