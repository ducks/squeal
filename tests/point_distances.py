"""Check point projection, distance and containment against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE pts (p point)"
    yield ("INSERT INTO pts VALUES ('(0,1)'), ('(-7,-2.4)'), ('(2,2)'), "
           "('(4.2,1.2)'), ('(Infinity,5)'), ('(NaN,NaN)'), (NULL)")
    for digits in [1, -3]:
        yield f"SET extra_float_digits TO {digits}"
        for shape in [
                "line '{3,4,-8}'", "line '{1,0,4}'", "line '{0,-1,8}'",
                "line '{NaN,1,5}'", "lseg '[(1,1),(2,2)]'",
                "lseg '[(2,2),(2,2)]'", "lseg '[(2,1),(2,4)]'",
                "box '(4,5),(0,0)'", "path '[(0,1),(3,3),(0,8)]'",
                "path '((0,1),(3,3),(0,8))'", "path '[(3,2)]'",
                "polygon '((0,1),(3,3),(0,8))'", "polygon '((1,2))'"]:
            yield f"SELECT p <-> {shape}, {shape} <-> p FROM pts"
            yield f"SELECT p <@ {shape} FROM pts"
            if shape.startswith(("line", "lseg", "box")):
                yield f"SELECT p ## {shape} FROM pts"
    yield "SELECT point '(1e308,0)' <@ line '{3,1,0}'"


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
        print(len(actual), 'point projection observations matched PostgreSQL')
