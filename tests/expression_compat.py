"""Compare transaction clocks, precision warnings and effective schemas."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/expressions.sql').read_text()
    block = script.split('-- Test parsing of a no-op cast')[0]
    upstream = [line for line in block.splitlines() if line.endswith(';')]
    assert len(upstream) == 19
    yield from upstream
    yield "SELECT current_time(2), localtime(3), localtimestamp(5), current_timestamp(1) LIMIT 0"
    yield "SELECT localtime(8)=localtime, current_time(99)=current_time"
    yield "SET client_min_messages = error"
    yield "SELECT current_time(7)=current_time, localtimestamp(12)=localtimestamp"
    yield "RESET client_min_messages"
    yield "BEGIN"
    for zone in ['UTC', 'America/Los_Angeles', 'Asia/Kathmandu']:
        yield f"SET TIME ZONE '{zone}'"
        yield ("SELECT localtime = now()::time, current_time = now()::timetz, "
               "current_date = date(now()), localtimestamp = now()::timestamp")
        for value in ['2025-07-12 01:02:03.456789+00','1965-01-01 23:59:59.99999+00',
                      '-infinity','infinity']:
            t = f"timestamptz '{value}'"
            yield f"SELECT {t}::time, {t}::time(1), {t}::timetz, {t}::timetz(3), date({t})"
    yield "SELECT NULL::timestamptz::time, NULL::timestamptz::timetz"
    yield "ROLLBACK"
    yield "CREATE SCHEMA clock_data"
    for path in ["'missing'", "missing, public", "clock_data, public", "pg_catalog", "''"]:
        yield f"SET search_path = {path}"
        yield "SELECT current_schema, current_schema(), current_schemas(true),current_schemas(false)"
    yield "RESET search_path"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for sql in statements():
            events = query(client, sql)
            assert not error_code(events), (sql, events)
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            data = [e['value_hex'] for e in events if e['tag'] == 'D']
            warnings = [tuple(e['fields'].get(k) for k in 'SCMDHP') for e in events if e['tag'] == 'N']
            results.append((sql, columns, data, warnings))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-expression-compat-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff[:5]
        print(len(actual), 'SQL value function observations matched PostgreSQL')
