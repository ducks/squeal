"""Check transaction-relative local and zoned clocks on two live servers."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    script = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/type_sanity.sql').read_text()
    clocks = [s.strip().rstrip(',') for s in script.splitlines() if s.startswith("  'now'::time")]
    assert clocks == ["'now'::time", "'now'::timestamp", "'now'::timetz", "'now'::timestamptz"]
    yield 'BEGIN'
    for zone in ['UTC', 'America/Los_Angeles', 'Asia/Kathmandu']:
        yield f"SET TIME ZONE '{zone}'"
        yield "SELECT 'now'::time = localtime, 'now'::timetz = current_time"
        yield "SELECT time ' NoW ' = localtime, timetz ' NOW ' = current_time"
        yield "SELECT 'now'::text::time = localtime, 'now'::text::timetz = current_time"
        for p in range(7):
            yield (f"SELECT 'now'::time({p}) = localtime({p}), 'now'::timetz({p}) = current_time({p}), "
                   f"time_in('now',1083,{p}) = localtime({p}), timetz_in('now',1266,{p}) = current_time({p})")
        yield 'CREATE TABLE clock_values AS SELECT ' + ', '.join(clocks)
        yield ('SELECT v.time = localtime, v.timestamp = localtimestamp, v.timetz = current_time, '
               'v.timestamptz = now() FROM clock_values v')
        yield "DROP TABLE clock_values"
    yield "CREATE TABLE stamps (a time(3), b timetz(4))"
    yield "INSERT INTO stamps VALUES ('now', 'now')"
    yield "SELECT a = localtime(3), b = current_time(4) FROM stamps"
    yield 'ROLLBACK'


def observe(port):
    result = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            assert not error_code(events), (sql, [e.get('fields') for e in events if e['tag']=='E'])
            metadata = [(c['name'], c['oid'], c['modifier']) for e in events
                        if e['tag']=='T' for c in e['columns']]
            data = rows(events)
            if sql.startswith('SELECT'):
                assert len(data) == 1 and all(v == 't' for v in data[0]), (sql, data)
            result.append((sql,metadata,data))

        for sql in statements():
            record(sql,query(client,sql))
        sql = "SELECT $1::time = localtime, $2::timetz = current_time"
        events = client.named_parse(sql, 'clocks')
        events += client.named_describe('clocks')
        events += client.named_bind('clocks',values=(b'now',b'NOW'))
        if not error_code(events):
            events += client.named_execute()
        client.sync()
        record(sql,events)
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-time-now-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base/'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        diff = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff[:3]
        print(len(actual), 'time and timetz observations matched PostgreSQL')
