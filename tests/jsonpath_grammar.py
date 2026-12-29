"""Compare path output and input diagnostics in the pinned SQL script."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/jsonpath.sql'
    queries = [line.split(';')[0] for line in path.read_text().splitlines()
               if line.startswith("select '") and "'::jsonpath;" in line]
    assert len(queries) > 190
    queries.extend(f"select '{expr}'::jsonpath" for expr in (
        "strict $.prices[*] ? (@ > 17)", "2 * (3 + 4)", "1 - (2 - 3)",
        "$.a[last - 2].b", "last + 1", "@.outside", "lax $.a ? (@ == 1)",
        "$ starts with $", "$ starts with $.x", "$ starts with $foo.x",
        "$ starts with $foo", "$.time(2.2)", "$.decimal(1e2)", "$.**{1e2}",
        "$.**{2147483648}", "TRUE", "NULL", "FALSE", "$?(!exists(@.x))",
        "$.decimal(0x10, -1)", "$.time(2147483648)", "$.**{1_0}",
    ))
    results = []
    with closing(Client(port)) as client:
        for sql in queries:
            events = query(client, sql)
            if error_code(events):
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, tuple(error.get(k) for k in 'CMDPH')))
            else:
                results.append((sql, frames(events)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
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
        errors = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in errors:
            print(a[0], a[1], b[1])
        assert not errors, len(errors)
        print(len(actual), 'JSONPath expressions matched PostgreSQL')
