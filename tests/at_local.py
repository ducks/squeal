"""Exercise timestamp VALUES, local-zone view deparsing and computed scan filters."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements(restart):
    yield "SET TimeZone TO 'America/Los_Angeles'"
    if not restart:
        path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
        lines = path.read_text().splitlines()
        local = [*lines[654:662], '\n'.join(lines[662:667]), lines[667], lines[669], *lines[671:673]]
        scans = [*lines[677:679], '\n'.join(lines[679:681]), lines[681]]
        assert len(local) == 13 and len(scans) == 4
        yield "SET DateStyle TO 'Postgres, MDY'"
        yield from local
        yield "SHOW TimeZone"
        yield from scans
        yield "SET DateStyle TO 'ISO, MDY'"
        yield "VALUES (timestamp '1978-07-07 19:38' AT LOCAL, timezone(timestamp '1978-07-07 19:38'))"
        yield "VALUES (2, 'b'),(1, 'a'),(3,NULL) ORDER BY 1 LIMIT 2"
        yield "VALUES (NULL::timestamp AT LOCAL), (timestamp 'infinity' AT LOCAL)"
        yield "VALUES (timestamptz '-infinity' AT LOCAL, timezone(timestamptz 'infinity'))"
        yield "CREATE VIEW wall AS SELECT timestamptz '2023-09-10 03:45:00.123456' AT LOCAL AS t, " \
              "timezone(timestamp '2023-09-10 03:45') AS instant"
        yield "CREATE TABLE events(ts timestamptz PRIMARY KEY)"
        yield "INSERT INTO events VALUES ('2001-02-03 04:00+00'), ('2001-02-03 05:00+00')"
    for zone in ('UTC', 'Australia/Sydney', 'America/New_York'):
        yield 'BEGIN'
        yield f"SET LOCAL TIME ZONE '{zone}'"
        yield "TABLE wall"
        yield "SELECT pg_get_viewdef('wall', true)"
        yield "VALUES (TIMESTAMP '2021-11-07 01:45' AT LOCAL), (TIMESTAMP '2021-03-14 02:45' AT LOCAL)"
        for expression in ("ts AT TIME ZONE 'UTC'", "ts AT LOCAL", "timezone(ts)", "timezone('UTC',ts)"):
            sql = f"SELECT * FROM events WHERE {expression} = '2001-02-03 04:00'"
            yield 'EXPLAIN (COSTS OFF) ' + sql
            yield sql
        yield 'ROLLBACK'
        yield "SHOW TimeZone"
    if restart:
        yield "SET DateStyle TO 'Postgres, MDY'"
        yield "SELECT pg_get_viewdef('wall',true)"
        yield "DROP VIEW wall"
        yield "DROP TABLE events"


def observe(port, restart):
    result = []
    with closing(NamedClient(port)) as client:
        for sql in statements(restart):
            events = query(client, sql)
            columns = [(c['name'], c['oid'], c['modifier']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDHPW')
                      for e in events if e['tag'] == 'E']
            commands = [e['command'] for e in events if e['tag'] == 'C']
            result.append((sql, columns, rows(events), commands, errors))
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-at-local-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            server = Server(base / 'native', base)
            try:
                actual.extend(observe(server.port, restart))
            finally:
                server.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for pair in diff[:12]:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'local timezone observations matched PostgreSQL')
