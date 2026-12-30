"""Bounded timestamptz instants, actual timezone rules and wire conversion phases."""
import socket
import struct
from extended_protocol_reference import Client
from sequence_value_cases import named_parse
from sequence_default_cases import success, failure
import copy_cases

VALUES = [
    '2026-01-15 12:00:00.1234567Z',
    '4714-12-31 BC', '4714-11-23 16:00:00-08 BC', '4714-11-24 00:00:00+00 BC',
    '0001-01-01 BC', '4713-01-02 BC',
    '0100-01-01 00:00:00-07:52:58 BC', '4714-12-31 16:07:02-07:52:58 BC',
    '2000-01-01', '1970-01-01 00:00:00Z', '0001-01-01 12:00:00Z',
    '11199-01-01 00:00:00Z', '205000-07-10 17:32:01 Europe/Helsinki',
    '9998-12-31 12:00:00Z', '1999-12-31 23:59:59.999999Z',
    '2026-01-15 12:34:56.123456+05:30', '2026-07-15 12:34:56-07',
    '2026-01-15 12:34:56 UTC', '2026-03-08 02:30:00 America/Los_Angeles',
    '2026-11-01 01:30:00 America/Los_Angeles', 'infinity', '-infinity', 'epoch',
    '1880-01-01 00:00:00 America/Los_Angeles',
    '9998-01-15 12:00:00 America/Los_Angeles',
    '9998-07-15 12:00:00 America/Los_Angeles',
    '2000-01-01 00:00:30+00:00:30', '2000-01-01 00:00:00-07:52:58',
]
MIXED_QUERIES = [
    "SELECT NULLIF('2026-01-15 12:00:00'::timestamp, '2026-01-15 12:00:00Z'::timestamptz)",
    "SELECT NULLIF('2026-01-15 12:00:00Z'::timestamptz, '2026-01-15 12:00:00'::timestamp)",
    "SELECT NULLIF('2026-01-15'::date, '2026-01-15 00:00:00Z'::timestamptz)",
    "SELECT NULLIF('2026-01-15 00:00:00Z'::timestamptz, '2026-01-15'::date)",
    "SELECT NULLIF('2026-01-15 12:00:00'::timestamp, '2026-01-16 12:00:00Z'::timestamptz)",
    "SELECT NULLIF('2026-01-15 12:00:00Z'::timestamptz, '2026-01-16 12:00:00'::timestamp)",
    "SELECT NULLIF('2026-01-15'::date, '2026-01-16 00:00:00Z'::timestamptz)",
    "SELECT NULLIF('2026-01-15 00:00:00Z'::timestamptz, '2026-01-16'::date)",
    "SELECT NULLIF('30000-01-01'::timestamp, NULL::timestamptz)",
    "SELECT COALESCE('2026-01-15 12:00:00'::timestamp, NULL::timestamptz), COALESCE(NULL::timestamp, '2026-01-15 12:00:00Z'::timestamptz)",
    "SELECT CASE WHEN true THEN '2026-01-15 12:00:00'::timestamp ELSE '2026-01-15 12:00:00Z'::timestamptz END",
    "SELECT CASE WHEN false THEN '2026-01-15 12:00:00Z'::timestamptz ELSE '2026-01-15 12:00:00'::timestamp END",
    "SELECT GREATEST('2026-01-15 12:00:00'::timestamp, '2026-01-15 16:00:00Z'::timestamptz), LEAST('2026-01-15 16:00:00Z'::timestamptz, '2026-01-15 12:00:00'::timestamp)",
    "SELECT '2026-01-15 12:00:00'::timestamp = '2026-01-15 20:00:00Z'::timestamptz, '2026-01-15 20:00:00Z'::timestamptz = '2026-01-15 12:00:00'::timestamp",
    "SELECT '2026-01-15'::date = '2026-01-15 08:00:00Z'::timestamptz, '2026-01-15 08:00:00Z'::timestamptz = '2026-01-15'::date",
    "SELECT '2026-01-15 12:00:00'::timestamp IN ('2026-01-15 20:00:00Z'::timestamptz), '2026-01-15 12:00:00'::timestamp IN ('2026-01-16 20:00:00Z'::timestamptz)",
    "SELECT '2026-01-15'::date IN ('2026-01-15 08:00:00Z'::timestamptz), '2026-01-15'::date IN ('2026-01-16 08:00:00Z'::timestamptz)",
    "SELECT '2026-01-15 12:00:00'::timestamp IN (NULL::timestamptz, '2026-01-15 20:00:00Z'::timestamptz), '2026-01-15 12:00:00'::timestamp IN (NULL::timestamptz, '2026-01-16 20:00:00Z'::timestamptz)",
    "SELECT '2026-01-15'::date IN (NULL::timestamptz, '2026-01-15 08:00:00Z'::timestamptz), '2026-01-15'::date IN (NULL::timestamptz, '2026-01-16 08:00:00Z'::timestamptz)",
    "SELECT '30000-01-01'::timestamp = NULL::timestamptz, NULL::timestamptz = '30000-01-01'::timestamp",
    "SELECT '30000-01-01'::timestamp IN (NULL::timestamptz)",
]
QUERIES = [f"SELECT '{value}'::timestamptz" for value in VALUES] + [
    "SELECT NULL::timestamptz, NULL::timestamptz(3)::text",
    "SELECT timestamp with time zone '2026-01-15 12:00:00Z'",
    "SELECT '2026-01-15 12:00:00Z'::timestamptz = '2026-01-15 04:00:00-08'::timestamptz",
    "SELECT '-infinity'::timestamptz < '0001-01-01 12:00:00Z'::timestamptz, 'infinity'::timestamptz > '9998-12-31 12:00:00Z'::timestamptz",
    "SELECT '2026-01-15'::date::timestamptz, '2026-01-15 12:00:00'::timestamp::timestamptz",
    "SELECT '2026-01-15 12:00:00Z'::timestamptz::date, '2026-01-15 12:00:00Z'::timestamptz::timestamp",
    "SELECT '2026-01-15 12:00:00Z'::text::timestamptz, '2026-01-15 12:00:00Z'::timestamptz::text",
    "SELECT oid, typname, typinput::oid FROM pg_type WHERE oid = 1184",
    "SELECT timestamptz_in('2026-01-15 12:00:00Z',0,-1), timestamptz_in(NULL,0,-1)",
    "SELECT COALESCE(NULL::timestamptz,'2026-01-15 12:00:00Z'::timestamptz)",
    "SELECT '2026-01-15 12:00:00Z'::timestamptz IN ('2026-01-15 04:00:00-08','2000-01-01')",
    'CREATE TABLE tz_values (id int, value timestamptz, rounded timestamptz(3))',
    "INSERT INTO tz_values VALUES (1,'2026-01-15 12:00:00.123456Z','2026-01-15 12:00:00.123456Z'), (2,'2026-01-15 04:00:00.123456-08','2026-01-15 04:00:00.123456-08'), (3,NULL,NULL), (4,'infinity','infinity'), (5,'-infinity','-infinity')",
    'SELECT * FROM tz_values ORDER BY id',
    'SELECT value, id FROM tz_values ORDER BY value, id',
    'SELECT DISTINCT rounded FROM tz_values ORDER BY rounded',
    'DROP TABLE tz_values',
] + [f"SELECT '2000-01-01 00:00:00.123456Z'::timestamptz({p}), '1999-12-31 23:59:59.876544Z'::timestamptz({p})" for p in range(7)] + MIXED_QUERIES

SCRIPTS = [
    "SET TimeZone='America/Los_Angeles';\n"
    "SELECT '2026-03-08 02:30:00'::timestamptz, '2026-11-01 01:30:00'::timestamptz;\n"
    "SELECT '2026-01-15 02:00:00Z'::timestamptz::timestamp, '2026-01-15 02:00:00Z'::timestamptz::date;\n"
    "SET DateStyle='Postgres, MDY'; SELECT '2026-07-15 12:34:56.1234Z'::timestamptz;\n"
    "SET TimeZone='UTC'; SELECT '2026-01-15 12:34:56.1234Z'::timestamptz;\n",
    "CREATE TABLE tz_tx (id int, value timestamptz);\n"
    "INSERT INTO tz_tx VALUES(1,'2000-01-01 00:00:00Z');\n"
    "BEGIN; INSERT INTO tz_tx VALUES(2,'2026-01-15 12:00:00Z'); ROLLBACK;\n"
    "SELECT * FROM tz_tx; DROP TABLE tz_tx;\n",
]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = errors = 0

    def query(sql):
        nonlocal exact
        results = [success(copy_cases.query(c, sql)) for c in clients]
        assert results[0] == results[1], (sql, results)
        exact += 1

    def observe(c, sql, oids=(), values=(), formats=(), results=()):
        c.events.clear()
        for operation in [lambda: c.parse(sql, oids), lambda: c.describe('S'),
                          lambda: c.bind(values, formats, results), lambda: c.describe('P'),
                          lambda: c.execute()]:
            if operation()[-1]['tag'] == 'E':
                break
        c.sync()
        return [(e['tag'], e['fields']['C'] if e['tag'] == 'E' else e['body_hex'])
                for e in c.events if e['direction'] == 'backend']

    def zone_change(c, zone):
        success(named_parse(c, 'tz_change', f"SET TimeZone='{zone}'"))
        c.send('B', b'tz_portal\0tz_change\0' + b'\0' * 6)
        c.send('H'); success(c.read_until({'2', 'E'}))
        c.send('E', b'tz_portal\0' + b'\0' * 4)
        c.send('H'); success(c.read_until({'C', 'E'}))
        for kind, name in [('P', 'tz_portal'), ('S', 'tz_change')]:
            c.send('C', kind.encode() + name.encode() + b'\0')
            c.send('H'); success(c.read_until({'3', 'E'}))

    try:
        for c in clients:
            c.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for zone in ['UTC', 'America/Los_Angeles']:
            query(f"SET TimeZone='{zone}'")
            for sql in MIXED_QUERIES:
                # Exact RowDescription comparisons verify NULLIF retains its
                # left operand's type, including the strict NULL fast path.
                query(sql)
            for sql in [
                "SELECT '2026-01-15 12:00:00'::timestamptz, '2026-07-15 12:00:00'::timestamptz",
                "SELECT '2026-03-08 02:30:00'::timestamptz, '2026-11-01 01:30:00'::timestamptz",
                "SELECT '2026-01-15 02:00:00Z'::timestamptz::date, '2026-01-15 02:00:00Z'::timestamptz::timestamp",
                "SELECT '2026-07-15'::date::timestamptz, '2026-01-15 12:00:00'::timestamp::timestamptz",
            ]:
                query(sql)
            for style in ['ISO, MDY', 'Postgres, MDY']:
                query(f"SET DateStyle='{style}'")
                query("SELECT '2026-01-15 12:34:56.1234Z'::timestamptz, '2026-07-15 12:34:56Z'::timestamptz, 'infinity'::timestamptz")
            query("SET DateStyle='ISO, MDY'")
            for binary in [0, 1]:
                for result_binary in [0, 1]:
                    values = [None, struct.pack('!q', 0), struct.pack('!q', -1), struct.pack('!q', 9223372036854775807)] if binary else [None, b'2026-01-15 12:00:00', b'2026-03-08 02:30:00', b'infinity']
                    values.append(struct.pack('!q', -211_813_488_000_000_000) if binary
                                  else b'4714-11-23 16:00:00-08 BC')
                    for value in values:
                        results = [observe(c, 'SELECT $1', [1184], [value], [binary], [result_binary]) for c in clients]
                        assert results[0] == results[1], (zone, binary, result_binary, value, results)
                        exact += 1
        query("SET TimeZone='UTC'")
        for sql, oids, values, formats in [
            ('SELECT $1', [1184], [b'\0' * 7], [1]),
            ('SELECT $1', [1184], [b'\0' * 9], [1]),
            ('SELECT $1', [1184], [b'2026-02-30'], [0]),
            ('SELECT $1', [1184], [struct.pack('!q', -211_813_488_000_000_001)], [1]),
            ('SELECT $1::timestamptz', [25], [b'2026-02-30'], [0]),
        ]:
            results = [observe(c, sql, oids, values, formats) for c in clients]
            assert results[0] == results[1], (sql, results)
            errors += 1

        for value in ['2000-01-01 00:00:00+01 UTC', '2000-01-01 00:00:00+01Z']:
            sql = f"SELECT '{value}'::timestamptz"
            results = [failure(copy_cases.query(c, sql)) for c in clients]
            assert results[0][0] == results[1][0] == '22007', (sql, results)
            errors += 1

        query('CREATE TABLE tz_copy (id int, value timestamptz)')
        query("SET TimeZone='America/Los_Angeles'")
        results = [success(copy_cases.copy(c, 'tz_copy',
                   b'1\t2026-03-08 02:30:00\n2\t2026-11-01 01:30:00\n3\t\\N\n', chunk=3))
                   for c in clients]
        assert results[0] == results[1], results
        exact += 1
        query("SET TimeZone='UTC'")
        query('SELECT COALESCE(id,NULL), COALESCE(value,NULL) FROM tz_copy ORDER BY id')
        query('BEGIN')
        query("SET LOCAL TimeZone='America/Los_Angeles'")
        query('SELECT COALESCE(value,NULL) FROM tz_copy ORDER BY id')
        query('ROLLBACK')
        query('SELECT COALESCE(value,NULL) FROM tz_copy ORDER BY id')
        query('BEGIN')
        query("SET LOCAL TimeZone='America/Los_Angeles'")
        query('COMMIT')
        query('SELECT COALESCE(value,NULL) FROM tz_copy ORDER BY id')
        query("SET TimeZone='America/Los_Angeles'")
        query('RESET TimeZone')
        query('SELECT COALESCE(value,NULL) FROM tz_copy ORDER BY id')
        query('DROP TABLE tz_copy')

        # Distinguish literal Parse, typed parameter Bind and runtime Execute.
        for sql, oids, values in [
            ("SELECT '2026-01-15 12:00:00'::timestamptz", [], []),
            ("SELECT '2026-01-15 12:00:00'::text::timestamptz", [], []),
            ("SELECT '2026-01-15 12:00:00' IN ('2026-01-15 12:00:00Z'::timestamptz)", [], []),
            ('SELECT $1', [1184], [b'2026-01-15 12:00:00']),
        ]:
            for change_after_bind in [False, True]:
                query("SET TimeZone='UTC'")
                results = []
                for c in clients:
                    success(c.parse(sql, oids))
                    if not change_after_bind:
                        zone_change(c, 'America/Los_Angeles')
                    success(c.bind(values))
                    if change_after_bind:
                        zone_change(c, 'America/Los_Angeles')
                    results.append(success(c.execute()))
                    success(c.sync())
                assert results[0] == results[1], (sql, change_after_bind, results)
                exact += 1

        # A stable runtime cast must not be preflighted before a preceding
        # volatile default. Failed insertion rolls back rows, not allocation.
        query('CREATE SEQUENCE tz_stable_seq')
        query("CREATE TABLE tz_stable_rows (id bigint DEFAULT nextval('tz_stable_seq'), stamp timestamptz)")
        sql = "INSERT INTO tz_stable_rows (stamp) VALUES (''::text::timestamptz)"
        results = [failure(copy_cases.query(c, sql)) for c in clients]
        assert results[0][0] == results[1][0] == '22007', (sql, results)
        errors += 1
        query("SELECT currval('tz_stable_seq')")
        query('SELECT COALESCE(id,NULL), COALESCE(stamp,NULL) FROM tz_stable_rows')
        query('DROP TABLE tz_stable_rows')
        query('DROP SEQUENCE tz_stable_seq')

        # Check the native UTC range and fractional rollover limit separately.
        # A failed insert must leave stored data unchanged.
        query("SET TimeZone='UTC'")
        query('CREATE TABLE tz_bounded (id int, value timestamptz)')
        query("INSERT INTO tz_bounded VALUES(1,'2000-01-01 00:00:00Z')")
        for value, code in [('4714-11-23 23:59:59+00 BC', '22008'),
                            ('2026-01-15 24:00:00.0000006Z', '22008')]:
            events = copy_cases.query(clients[1], f"INSERT INTO tz_bounded VALUES(2,'{value}'::timestamptz)")
            assert copy_cases.error_code(events) == code, (value, events)
            query('SELECT COALESCE(id,NULL), COALESCE(value,NULL) FROM tz_bounded')
        for expression in [
            "'2000-01-01 00:00:00Z'",
            "'2000-01-01 00:00:00Z'::timestamptz",
            "'2000-01-01 00:00:00'::text::timestamptz",
            "'2000-01-01'::timestamp::timestamptz",
            'NULL::timestamptz',
        ]:
            for sql in [
                f'ALTER TABLE tz_bounded ALTER value SET DEFAULT {expression}',
                f'CREATE TABLE tz_default_rejected (value timestamptz DEFAULT {expression})',
            ]:
                query(sql)
            query('INSERT INTO tz_default_rejected DEFAULT VALUES')
            query('SELECT COALESCE(value,NULL) FROM tz_default_rejected')
            query('DROP TABLE tz_default_rejected')
        for sql in [
            "CREATE TABLE tz_default_rejected (value text DEFAULT '2000-01-01 00:00:00Z'::timestamptz::text)",
            "CREATE TABLE tz_default_rejected (value timestamp DEFAULT '2000-01-01 00:00:00Z'::timestamptz::timestamp)",
        ]:
            query(sql)
            query('INSERT INTO tz_default_rejected DEFAULT VALUES')
            query('SELECT COALESCE(value,NULL) FROM tz_default_rejected')
            query('DROP TABLE tz_default_rejected')
        query('INSERT INTO tz_bounded(id) VALUES(2)')
        query('SELECT COALESCE(id,NULL), COALESCE(value,NULL) FROM tz_bounded ORDER BY id')
        query('DROP TABLE tz_bounded')
    finally:
        for c in clients:
            c.close()
    print(f'{exact} timestamptz conversations matched exact frames; {errors} error-phase conversations compared SQLSTATE separately. Range/precision bounds checked without parity credit.')
