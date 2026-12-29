"""Compare matching sessions for simple SQL queries, result metadata and errors."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import rows
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, queries):
    results = []
    with closing(Client(port)) as client:
        for sql in queries:
            events = query(client, sql)
            if error_code(events):
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, tuple(error.get(k) for k in 'CMDPH')))
            else:
                columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                           for e in events if e['tag'] == 'T' for c in e['columns']]
                tags = [e['tag'] for e in events]
                results.append((sql, (columns, rows(events), tags)))
    return results


def compare(queries, label):
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, queries)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, queries)
        finally:
            server.kill()
        errors = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in errors:
            print(a[0], a[1], b[1])
        assert not errors, len(errors)
        print(len(actual), label, 'comparisons matched PostgreSQL')
