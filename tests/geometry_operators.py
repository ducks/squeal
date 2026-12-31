"""Compare point arithmetic, predicates and geometry text output."""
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
    yield "SELECT p FROM coords WHERE p[0] BETWEEN -8 AND 2"
    yield "SELECT p FROM coords WHERE p[1] NOT BETWEEN 2 AND 7"
    for digits in [1, 0, -3, -13]:
        yield f"SET extra_float_digits TO {digits}"
        for point in ["(2.5000005,7)", "(1.25,-8.4)", "(0,0)", "(NaN,2)", "(Infinity,-1)"]:
            q = f"point '{point}'"
            yield f"SELECT p + {q}, p - {q}, p * {q}, p <> {q}, slope(p,{q}) FROM coords"
            yield f"SELECT p ?- {q}, p ?| {q}, isvertical(p,{q}), ishorizontal(p,{q}) FROM coords"
            if point != "(0,0)":
                yield f"SELECT p / {q} FROM coords"
        shape = "polygon '((1.34,3),(0,5),(6,6))'"
        yield f"SELECT {shape}, # {shape}, npoints({shape}), @@ {shape}, poly_center({shape})"
        yield "SELECT point(circle '<(0.9876543210123456,2),1.4>'), npoints(path '[(1,2),(3,4)]')"
        yield "SELECT line '{1.2345678901234567,2,3}', point '(1.23456789,2.3)'::text"
        yield "SELECT point '(1e-300,2)' * point '(1e-300,3)'"
        yield "SELECT point '(1,2)' / point '(1e300,3)'"
        yield "SELECT point '(1,2)' / point '(0,0)'"
        yield "SELECT point '(1.79e308,2)' + point '(1e307,3)'"


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
            assert not code or code in ("22003","22012"), (sql, events)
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
        print(len(actual), 'geometric point observations matched PostgreSQL')
