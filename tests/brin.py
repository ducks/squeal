"""Compare timestamp BRIN DDL, writes and index lifetimes with PostgreSQL 18.7."""
import json
import tempfile
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    client = NamedClient(port)
    results = []

    def sql(statement, code=None):
        events = query(client, statement)
        assert error_code(events) == code, (statement, events)
        results.append(dict(sql=statement, sqlstate=code, rows=rows(events)))

    def index_oid():
        events = query(client, "SELECT 'events_created_at_idx'::regclass::oid")
        assert error_code(events) is None, events
        return int(rows(events)[0][0])

    try:
        sql("SELECT 'notadate'::timestamp", '22007')
        sql("SELECT '  Unknown  '::timestamp", '22007')
        sql('CREATE TABLE events (id int, created_at timestamp, seen_at timestamptz)')
        sql("INSERT INTO events VALUES (1,'2026-05-01','2026-05-01 01:00:00+01'),(2,NULL,NULL)")
        sql('CREATE UNIQUE INDEX invalid ON events USING brin (created_at)', '0A000')
        sql('CREATE INDEX invalid ON events USING brin (created_at DESC)', '0A000')
        sql('CREATE INDEX invalid ON events USING brin (created_at NULLS FIRST)', '0A000')
        sql('CREATE INDEX invalid ON events USING brin (created_at) INCLUDE (id)', '0A000')
        sql('CREATE INDEX invalid ON events USING brin (missing)', '42703')
        sql("SELECT 'invalid'::regclass", '42P01')

        create = 'CREATE INDEX ON public.events USING brin (created_at)'
        sql(create)
        sql("SELECT 'events_created_at_idx'::regclass")
        original = index_oid()
        sql('CREATE INDEX events_created_at_idx ON events USING brin (seen_at)', '42P07')
        sql('BEGIN')
        sql(create)
        sql("SELECT 'events_created_at_idx1'::regclass")
        sql('DROP INDEX events_created_at_idx')
        sql("INSERT INTO events VALUES (3,'2001-01-01',NULL)")
        sql('ROLLBACK')
        sql("SELECT 'events_created_at_idx1'::regclass", '42P01')
        assert index_oid() == original

        statement = 'CREATE INDEX by_seen ON events USING brin (seen_at)'
        assert error_code(client.named_parse(statement, 'create_brin')) is None
        client.sync()
        sql("SELECT 'by_seen'::regclass", '42P01')
        assert error_code(client.named_bind('create_brin')) is None
        assert error_code(client.named_execute()) is None
        client.sync()
        sql("SELECT 'by_seen'::regclass")
        sql("INSERT INTO events VALUES (4,'2026-05-01','2026-05-01 00:00:00+00'),(5,NULL,NULL)")
        data = b'6\t2025-10-05 16:20:00.123456\t\\N\n7\t\\N\t2030-01-01 19:00:00-05\n'
        assert error_code(copy(client, 'events', data, chunk=1)) is None
        bad = b'8\t2000-01-01\t\\N\n9\tbad\t\\N\n'
        failed = copy(client, 'events', bad, chunk=1)
        assert error_code(failed) == '22007', failed
        sql('SELECT * FROM events ORDER BY id')

        sql('DROP INDEX events_created_at_idx')
        sql("SELECT 'events_created_at_idx'::regclass", '42P01')
        sql(create)
        assert index_oid() != original
        sql('DROP TABLE events')
        sql("SELECT 'events_created_at_idx'::regclass", '42P01')
        sql("SELECT 'by_seen'::regclass", '42P01')
    finally:
        client.close()
    return results


def check():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'squeal', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
    return dict(comparisons=len(actual), upstream_pass_credit=0, cases=actual)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
