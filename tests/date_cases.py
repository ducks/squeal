"""Independent PostgreSQL date range, format, cast and wire comparisons."""
import random
import socket
import struct
from extended_protocol_reference import Client
import copy_cases

VALUES = ['2000-01-01', '1999-12-31', '1970-01-01', '2026-12-05', '2000-02-29',
          '0001-01-01 BC', '0001-02-29 BC', '0001-01-01 AD', '4714-11-24 BC',
          '5874897-12-31', 'infinity', '-infinity', '+infinity', 'epoch', ' 2026-1-2 ',
          '', '0000-01-01', '1900-02-29', '2026-13-01', '2026-01-32',
          '4714-11-23 BC', '5874898-01-01', '2026-12-20 18:43:32.123456',
          '2024-02-29T23:59:59', '2001-01-01 24:00:00', '2024-02-29 27:00:00']
QUERIES = [f"SELECT '{value}'::date" for value in VALUES] + [
    "SELECT date '2026-12-05', date_in('2000-01-01'), date_in(NULL)",
    "SELECT pg_input_is_valid('2000-02-29', 'date'), pg_input_is_valid('1900-02-29', 'date')",
    "SELECT * FROM pg_input_error_info('2026-13-01', 'date')",
    "SELECT '2000-01-01'::date::text, '2000-01-01'::date::varchar(4), '2000-01-01'::date::name",
    "SELECT '2000-01-01'::text::date, '2000-01-01'::varchar::date, '2000-01-01'::name::date",
    "SELECT '1999-12-31'::date::timestamp, '2000-01-01'::date::timestamp(3)",
    "SELECT '1999-12-31 23:59:59.999999'::timestamp::date, '2000-01-01 23:59:59'::timestamp::date",
    "SELECT '-infinity'::date::timestamp, 'infinity'::timestamp::date",
    "SELECT '294276-12-31'::date::timestamp", "SELECT '294277-01-01'::date::timestamp",
    "SELECT '5874897-12-31'::date::timestamp", 'SELECT NULL::date::int', 'SELECT NULL::bool::date',
    "SELECT COALESCE(NULL::date, '2000-01-01'), NULLIF('2000-01-01'::date, '2000-01-01')",
    "SELECT GREATEST('infinity'::date, '5874897-12-31'::date), LEAST('-infinity'::date, '4714-11-24 BC'::date)",
    'CREATE TABLE date_values (id int, day date, stamp timestamp)',
    "INSERT INTO date_values VALUES (1, '2000-01-01', '1999-12-31'), (2, '-infinity', 'infinity'), (3, NULL, NULL)",
    "INSERT INTO date_values VALUES (4, '1999-12-31 23:59:59'::timestamp, '2000-01-01'::date)",
    'SELECT * FROM date_values ORDER BY day, id',
    'SELECT DISTINCT day FROM date_values ORDER BY day',
    "INSERT INTO date_values VALUES (5, '2000-01-01', NULL), (6, '1900-02-29', NULL)",
    'SELECT * FROM date_values ORDER BY id', 'DROP TABLE date_values',
]
SCRIPTS = [
    "SET DateStyle = 'Postgres, MDY'; SELECT '2026-12-05'::date, '0001-01-01 BC'::date::text;\n"
    "BEGIN; SET LOCAL DateStyle = 'ISO, MDY'; SELECT '2026-12-05'::date::text; ROLLBACK;\n"
    "SELECT '2026-12-05'::date::text; RESET DateStyle;\n",
    "CREATE TABLE date_copy (day date);\nCOPY public.date_copy FROM stdin;\n"
    "4714-11-24 BC\n5874897-12-31\ninfinity\n\\N\n\\.\n"
    "SELECT * FROM date_copy ORDER BY day;\nDROP TABLE date_copy;\n",
]


def check_protocol(reference_port, squeal_port):
    rng = random.Random(1082)
    days = [-2147483648, 2147483647, -2451545, 2145031948, -10957, -1, 0, 1]
    days += [rng.randrange(-2451545, 2145031949) for _ in range(64)]
    clients = [Client(reference_port), Client(squeal_port)]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for raw in [None] + [struct.pack('!i', value) for value in days]:
            for formats in [[0, 0], [1, 0]]:
                results = []
                for client in clients:
                    client.events.clear()
                    for step in [lambda: client.parse('SELECT $1::date, $1::date::text', [1082]),
                                 lambda: client.describe('S'), lambda: client.bind([raw], [1], formats),
                                 lambda: client.describe('P'), lambda: client.execute()]:
                        reply = step()
                        assert reply[-1]['tag'] != 'E', (raw, reply)
                    client.sync()
                    results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
                assert results[0] == results[1], (raw, formats, results)
                count += 1
        for raw in [struct.pack('!i', value) for value in [-2451546, 2145031949, 2147483646]]:
            for client in clients:
                client.parse('SELECT $1::date', [1082])
                result = client.bind([raw], [1])
                assert copy_cases.error_code(result) == '22008', result
                client.sync()
    finally:
        for client in clients:
            client.close()
    print(f'{count} date protocol conversations matched metadata and values exactly; 3 invalid binary dates matched Bind-phase SQLSTATE.')
