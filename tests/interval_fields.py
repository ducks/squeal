"""Compare interval input fields, positions, table values and soft errors."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import rows
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def input_queries():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    block = path.read_text().split('-- test interval operators')[0]
    queries = [s for s in block.splitlines() if s.startswith(('SET ', 'SELECT ', 'INSERT ', 'CREATE '))]
    queries.append("SELECT * FROM interval_tbl")
    for literal in (
        '0-11', '-0-11', '1-2', '+1-3 -2 +00:01:02', '-1-3 +2 -00:01',
        '1-12', '0-23', '2.5 years', '-0.125 year', '0.375 year', '1.2 months',
        '1.25 months', '-1.25 months', 'P1.5M', 'P1.5Y', '1.5 decades',
        '0.5 century', '1 millennium', '@ 0', '@ 1 mon 2 days -04:03:02 ago',
        '@ 2 DAYS AGO', '2 03:04', '2.5 01:00', '-1 +23:59:59.123456',
        '500 seconds 99 milliseconds 51 microseconds', '5.5 seconds 3 milliseconds',
        '1:20:05 5 microseconds', '1 second 2 seconds', '1 day 1 day',
        '1-2 3 months', '1 day 2 03:00', '2 days ago ago', 'ago', '@', '',
        '  INVALID DAY ', '2147483648 days', '-2147483649 days', '2147483647 years',
        '178956971 years', '9223372036854775808 us', '1:61', '1:02:62',
    ):
        queries.append(f"SELECT interval '{literal}'")
    return queries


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


if __name__ == '__main__':
    compare(input_queries(), 'interval field')
