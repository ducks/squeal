"""Check in-memory sort tie ordering against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE tied (id int, a float8, b real, c float8, addr inet)"
    first = 0
    for count in (0, 1, 6, 7, 8, 19, 39, 40, 41, 61, 137, 250):
        if count:
            values = []
            for i in range(first, count):
                a = ["NULL", "'NaN'", "'Infinity'", "2", "0", "'-Infinity'", "'-0'"][i % 7]
                b = ["NULL", "1", "1", "0", "2"][i % 5]
                values.append(f"({i},{a},{b},{i%3},'192.0.2.{i%4}')")
            yield "INSERT INTO tied VALUES " + ",".join(values)
            first = count
        for keys in ["a, b", "a DESC, c, b DESC", "a, b DESC", "addr"]:
            yield f"SELECT id FROM tied ORDER BY {keys}"
        yield "SELECT id, a AS primary_key, c FROM tied ORDER BY primary_key, 3"
        yield "SELECT id, b, a FROM tied ORDER BY 2, 3 DESC"
    yield "CREATE TABLE presorted (id int, a float8, b float8)"
    yield "INSERT INTO presorted VALUES " + ",".join(f"({i},{i//12},0)" for i in range(120))
    yield "SELECT id FROM presorted ORDER BY a,b"
    yield "SELECT id FROM presorted ORDER BY a DESC,b DESC"
    yield "SELECT id FROM presorted ORDER BY b,b+1"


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
        assert not diff, (len(diff), [(x[0], len(x[1])) for x, _ in diff])
        print(len(actual), 'tie ordering observations matched PostgreSQL')
