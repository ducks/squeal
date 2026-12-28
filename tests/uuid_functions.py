"""Compare RFC UUID extraction, generation, calendar shifts and index recovery."""
from contextlib import closing
from pathlib import Path
import tempfile
import uuid

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def series(client, sql):
    client.send('Q', sql.encode() + b'\0')
    records = []
    while len(records) <= 10000:
        records.extend(client.read_until({'D', 'Z'}))
        if records[-1]['tag'] == 'Z':
            return records
    raise AssertionError('unexpected series length')


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check("SET TimeZone = 'UTC'")
        check("SELECT uuid_extract_version(uuidv4()), uuid_extract_version(uuidv7())")
        check("SELECT uuid_extract_version(NULL), uuid_extract_timestamp(NULL), uuidv7(NULL)")
        check("SELECT uuid_extract_timestamp(gen_random_uuid())")
        for sample in ('C232AB00-9414-11EC-B3C8-9F6BDECED846',
                       '017F22E2-79B0-7CC3-98C4-DC0C0C07398F',
                       '00000000-0000-1000-8000-000000000000',
                       'ffffffff-ffff-7fff-8000-000000000000',
                       '11111111-1111-5111-8111-111111111111',
                       '11111111-1111-1111-1111-111111111111'):
            check(f"SELECT uuid_extract_version('{sample}'), uuid_extract_timestamp('{sample}')")
        for shift in ('infinity', '-infinity', '-1000 years', '9000 years'):
            check(f"SELECT uuidv7('{shift}'::interval)", '22008')
        check("SELECT uuid_extract_timestamp(uuidv7('1 day'::interval)) > now()")
        check("SELECT uuid_extract_timestamp(uuidv7('1000 years')) > now() + '999 years'::interval")
        check("SELECT 'Tuesday, February 22, 2022 2:22:22.00 PM GMT+05:00'::timestamptz")
        check("SELECT 'Saturday, January 4, 2020 12:02:00 AM GMT-02:00'::timestamptz")
        check("SET TimeZone = 'America/Los_Angeles'")
        check("SELECT '2024-02-29 11:10'::timestamptz + '1 year'::interval")
        check("SELECT '2024-03-09 12:10'::timestamptz + '1 day'::interval")
        check("SELECT '2024-03-09 12:10'::timestamptz + '24 hours'::interval")
        check("SELECT '10888-07-01 12:00'::timestamptz, '10888-01-01 12:00'::timestamptz")
        if not restart:
            values = series(client, 'SELECT uuidv7() FROM generate_series(1,1000) i')
            assert not error_code(values), values[:3]
            ids = [uuid.UUID(v[0]) for v in rows(values)]
            assert len(ids) == len(set(ids)) == 1000 and ids == sorted(ids)
            assert all(v.version == 7 and v.variant == uuid.RFC_4122 for v in ids)
            years = series(client, "SELECT y, uuid_extract_timestamp(uuidv7((y || ' years')::interval)) "
                          "FROM generate_series(1970-extract(year from now())::int, "
                          "10888-extract(year from now())::int) y")
            assert not error_code(years), years[:3]
            assert [int(ts.split('-')[0]) for _, ts in rows(years)] == list(range(1970,10889))
            check('CREATE TABLE events (id uuid, i int)')
            check("INSERT INTO events VALUES ('017F22E279B07CC398C4DC0C0C07398F',1)")
            check("INSERT INTO events VALUES ('bad',2)", '22P02')
            check('CREATE UNIQUE INDEX event_unique ON events (id)')
            check('CREATE INDEX event_order ON events USING btree (id)')
            check('CREATE TABLE samples (v uuid DEFAULT uuidv7())')
            check("INSERT INTO samples VALUES ('017F22E279B07CC398C4DC0C0C07398F'),(uuidv7()),(NULL)")
            check('CREATE INDEX event_hash ON samples USING hash (v uuid_ops)')
            check('CREATE TABLE ranked (id uuid, item int)')
            check("INSERT INTO ranked VALUES ('017F22E279B07CC398C4DC0C0C07398F',1),"
                  "(NULL,2),('22222222222222222222222222222222',3)")
            check('CREATE INDEX by_id ON ranked (id)')
        check('INSERT INTO samples DEFAULT VALUES')
        check('SELECT uuid_extract_version(v) FROM samples ORDER BY v')
        check('SET enable_seqscan = off')
        check('SET enable_bitmapscan = off')
        check("EXPLAIN (COSTS OFF) SELECT v FROM samples WHERE v='017F22E279B07CC398C4DC0C0C07398F'")
        check("SELECT v FROM samples WHERE v='017F22E279B07CC398C4DC0C0C07398F'")
        scan = "SELECT item FROM ranked WHERE id >= '017F22E279B07CC398C4DC0C0C07398F' ORDER BY id DESC"
        check('EXPLAIN (COSTS OFF) ' + scan)
        check(scan)
        check('RESET enable_seqscan')
        check('RESET enable_bitmapscan')
        check("INSERT INTO events VALUES ('017F22E279B07CC398C4DC0C0C07398F',2)", '23505')
        check("SELECT id FROM events ORDER BY id")
        check("SELECT count(*) FROM pg_class WHERE relkind='i' AND relname LIKE 'event_%'")
        check("EXPLAIN (COSTS OFF) SELECT count(*) FROM events WHERE "
              "id <> '017F22E279B07CC398C4DC0C0C07398F' OR id < '11111111111111111111111111111111' "
              "OR id = '22222222222222222222222222222222'")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-uuid-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'UUID function observations matched PostgreSQL')
