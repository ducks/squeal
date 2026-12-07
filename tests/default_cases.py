"""Literal defaults, deferred assignment coercion and explicit DEFAULT writes."""
import socket
import struct

from extended_protocol_reference import Client
import copy_cases


QUERIES = [
    "CREATE TABLE default_types (n int NOT NULL DEFAULT -7, flag bool DEFAULT false, label text DEFAULT 'seed', missing text DEFAULT NULL, items int[] DEFAULT '{1,NULL,2}'::int[], document jsonb DEFAULT '{\"b\":1,\"a\":2}'::jsonb, score float8 DEFAULT '1.25'::float8)",
    'INSERT INTO default_types DEFAULT VALUES',
    'INSERT INTO default_types (n, label) VALUES (1, DEFAULT)',
    'INSERT INTO default_types (n) VALUES (2)',
    'INSERT INTO default_types VALUES (3)',
    'INSERT INTO default_types (n, label, flag) VALUES (4, NULL, NULL)',
    'INSERT INTO default_types (n, label) VALUES (5, (DEFAULT))',
    'SELECT * FROM default_types ORDER BY n',
    'DROP TABLE default_types',
    "CREATE TABLE default_precision (id int DEFAULT 1, label varchar(2) DEFAULT 'long'::varchar(2), words varchar(2)[] DEFAULT '{long}'::varchar(2)[], moment timestamp(2) DEFAULT '2026-12-07 12:34:56.129'::timestamp)",
    'INSERT INTO default_precision DEFAULT VALUES',
    'INSERT INTO default_precision (id) VALUES (2)',
    'SELECT * FROM default_precision ORDER BY id',
    'DROP TABLE default_precision',
    'CREATE TABLE default_none (n int, label text)',
    'INSERT INTO default_none DEFAULT VALUES',
    'INSERT INTO default_none (n) VALUES ((DEFAULT))',
    'INSERT INTO default_none VALUES (DEFAULT, DEFAULT)',
    'SELECT * FROM default_none',
    'DROP TABLE default_none',
    'CREATE TABLE default_unary (small smallint DEFAULT (-32768), large bigint DEFAULT -9223372036854775808)',
    'INSERT INTO default_unary DEFAULT VALUES',
    'SELECT * FROM default_unary',
    'DROP TABLE default_unary',
]

SCRIPTS = [
    "CREATE TABLE default_transaction (id int DEFAULT 7, label text DEFAULT 'seed');\n"
    'BEGIN; INSERT INTO default_transaction DEFAULT VALUES; ROLLBACK;\n'
    'SELECT * FROM default_transaction;\n'
    'BEGIN; INSERT INTO default_transaction DEFAULT VALUES; COMMIT;\n'
    'SELECT * FROM default_transaction;\nDROP TABLE default_transaction;\n',
    "CREATE TABLE default_copy (id int DEFAULT 7, label text DEFAULT 'seed', flag bool DEFAULT true);\n"
    'COPY default_copy (id) FROM stdin;\n1\n2\n\\.\n'
    'COPY default_copy (id, label) FROM stdin;\n3\t\\N\n\\.\n'
    'COPY default_copy (label) FROM stdin;\nprovided\n\\.\n'
    'SELECT * FROM default_copy ORDER BY id;\nDROP TABLE default_copy;\n',
    "SET DateStyle TO 'ISO, MDY';\n"
    "CREATE TABLE default_context (id int, label text DEFAULT '2026-12-07 12:34:56.123'::timestamp::text, scaled jsonb DEFAULT '1.0'::jsonb, scaled_more jsonb DEFAULT '1.000'::jsonb);\n"
    'INSERT INTO default_context (id) VALUES (1);\n'
    "SET DateStyle TO 'Postgres, MDY';\n"
    'INSERT INTO default_context (id, label, scaled, scaled_more) VALUES (2, DEFAULT, DEFAULT, DEFAULT);\n'
    'COPY default_context (id) FROM stdin;\n3\n\\.\n'
    "SET DateStyle TO 'ISO, MDY';\n"
    'COPY default_context (id) FROM stdin;\n4\n\\.\n'
    'SELECT * FROM default_context ORDER BY id;\nDROP TABLE default_context;\n',
]


def _success(events):
    assert copy_cases.error_code(events) is None, events
    return copy_cases.frames(events)


def _failure(events):
    errors = [event for event in events if event['tag'] == 'E']
    assert len(errors) == 1, events
    fields = errors[0]['fields']
    return fields['C'], fields['M']


def _prepared(client, sql, oids=(), values=(), formats=()):
    client.events.clear()
    for step in [lambda: client.parse(sql, oids), lambda: client.describe('S'),
                 lambda: client.bind(values, formats), lambda: client.describe('P'),
                 lambda: client.execute(), lambda: client.sync()]:
        _success(step())
    return [(event['tag'], event['body_hex']) for event in client.events if event['direction'] == 'backend']


def _bad_rows(client):
    result = copy_cases.query(client,
        'SELECT id::text AS id, word::text AS word, words::text AS words FROM default_bad ORDER BY id')
    _success(result)
    rows = [event['value_hex'] for event in result if event['tag'] == 'D']
    assert rows == [['31', None, None], ['32', '6f6b', '7b6f6b7d']], rows
    return copy_cases.frames(result)


def _copy(client, table, data):
    client.send('Q', f'COPY {table} FROM STDIN'.encode() + b'\0')
    initial = client.read_until({'G', 'E'})
    if copy_cases.error_code(initial) is not None:
        return initial + client.read_until({'Z'}), 'Start'
    assert initial[-1]['tag'] == 'G', initial
    for offset in range(0, len(data), 3):
        client.send('d', data[offset:offset + 3])
    client.send('c')
    return initial + client.read_until({'Z'}), 'CopyDone'


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = 0
    failures = 0
    phases = []
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            _success(copy_cases.query(client,
                "CREATE TABLE defaults_guard (id int DEFAULT 7 NOT NULL, label text DEFAULT 'seed', flag bool DEFAULT true)"))
        for sql, oids, values, formats in [
                ('INSERT INTO defaults_guard VALUES ($1, DEFAULT, DEFAULT)', [23], [struct.pack('!i', 1)], [1]),
                ('INSERT INTO defaults_guard VALUES ($1, $2, DEFAULT)', [23, 25], [struct.pack('!i', 2), None], [1, 0]),
                ('INSERT INTO defaults_guard DEFAULT VALUES', [], [], []),
        ]:
            results = [_prepared(client, sql, oids, values, formats) for client in clients]
            assert results[0] == results[1], (sql, results)
            exact += 1
        results = []
        for client in clients:
            result = copy_cases.query(client,
                'SELECT COALESCE(id, NULL), COALESCE(label, NULL), COALESCE(flag, NULL) FROM defaults_guard ORDER BY id')
            _success(result)
            rows = [event['value_hex'] for event in result if event['tag'] == 'D']
            assert rows == [['31', '73656564', '74'], ['32', None, '74'], ['37', '73656564', '74']], rows
            results.append(copy_cases.frames(result))
            _success(copy_cases.query(client, 'DROP TABLE defaults_guard'))
        assert results[0] == results[1], results
        exact += 1

        for client in clients:
            _success(copy_cases.query(client,
                "CREATE TABLE default_bad (id int DEFAULT 7 NOT NULL, word varchar(2) DEFAULT 'long', words varchar(2)[] DEFAULT '{long}')"))
            _success(copy_cases.query(client, 'INSERT INTO default_bad VALUES (1, NULL, NULL)'))
            _success(copy_cases.query(client, "INSERT INTO default_bad VALUES (2, 'ok', '{ok}')"))
        for sql, code in [
                ('INSERT INTO default_bad DEFAULT VALUES', '22001'),
                ('INSERT INTO default_bad (id, words) VALUES (3, NULL)', '22001'),
                ('INSERT INTO default_bad (id, word) VALUES (3, NULL)', '22001'),
                ('INSERT INTO default_bad VALUES (3, DEFAULT, NULL)', '22001'),
                ("INSERT INTO default_bad VALUES (3, 'ok', '{ok}'), (4, DEFAULT, NULL)", '22001'),
                ('INSERT INTO default_bad VALUES (NULL, NULL, NULL)', '23502'),
        ]:
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == code and results[0] == results[1], (sql, results)
            rows = [_bad_rows(client) for client in clients]
            assert rows[0] == rows[1], rows
            failures += 1
            exact += 1

        for sql, oids, values in [
                ('INSERT INTO default_bad DEFAULT VALUES', [], []),
                ('INSERT INTO default_bad (id, words) VALUES ($1, $2)', [23, 1015], [b'3', None]),
                ('INSERT INTO default_bad (id, word) VALUES ($1, $2)', [23, 1043], [b'3', None]),
        ]:
            results = []
            observed = []
            for client in clients:
                _success(client.parse(sql, oids))
                _success(client.describe('S'))
                result = client.bind(values)
                phase = 'Bind'
                if copy_cases.error_code(result) is None:
                    result = client.execute()
                    phase = 'Execute'
                results.append(_failure(result))
                observed.append(phase)
                _success(client.sync())
            assert results[0][0] == '22001' and results[0] == results[1], (sql, results)
            phases.append({'sql': sql, 'reference': observed[0], 'squeal': observed[1]})
            rows = [_bad_rows(client) for client in clients]
            assert rows[0] == rows[1], rows
            failures += 1
            exact += 1

        for columns in ['(id, words)', '(id, word)']:
            observed = [_copy(client, f'default_bad {columns}', b'3\t\\N\n') for client in clients]
            results = [_failure(events) for events, _ in observed]
            assert results[0][0] == '22001' and results[0] == results[1], results
            phases.append({'sql': f'COPY default_bad {columns}', 'reference': observed[0][1], 'squeal': observed[1][1]})
            rows = [_bad_rows(client) for client in clients]
            assert rows[0] == rows[1], rows
            failures += 1
            exact += 1
        observed = [_copy(client, 'default_bad (id)', b'') for client in clients]
        results = [_failure(events) for events, _ in observed]
        assert results[0][0] == '22001' and results[0] == results[1], results
        phases.append({'sql': 'COPY default_bad (id) with no rows', 'reference': observed[0][1], 'squeal': observed[1][1]})
        failures += 1

        for table, definition, code in [
                ('default_stable_input', "value timestamp DEFAULT ''::text::timestamp", '22007'),
                ('default_stable_output', "value int DEFAULT '2026-12-07 12:34:56'::timestamp::text::int", '22P02'),
        ]:
            for client in clients:
                _success(copy_cases.query(client, f'CREATE TABLE {table} (id int, {definition})'))
            observed = [_copy(client, f'{table} (id)', b'') for client in clients]
            results = [_success(events) for events, phase in observed if phase == 'CopyDone']
            assert len(results) == 2 and results[0] == results[1], observed
            exact += 1
            observed = [_copy(client, f'{table} (id)', b'1\n') for client in clients]
            results = [_failure(events) for events, _ in observed]
            assert results[0][0] == code and results[0] == results[1], (table, results)
            assert [phase for _, phase in observed] == ['CopyDone', 'CopyDone'], observed
            phases.append({'sql': f'COPY {table} (id) with one row', 'reference': observed[0][1], 'squeal': observed[1][1]})
            failures += 1
            results = []
            for client in clients:
                rows = copy_cases.query(client, f'SELECT id::text, value::text FROM {table} ORDER BY id')
                results.append(_success(rows))
                assert not any(event['tag'] == 'D' for event in rows), rows
            assert results[0] == results[1], results
            exact += 1
            observed = [_copy(client, f'{table} (id, value)', b'2\t\\N\n') for client in clients]
            results = [_success(events) for events, _ in observed]
            assert results[0] == results[1], results
            exact += 1
            results = []
            for client in clients:
                rows = copy_cases.query(client, f'SELECT id::text, value::text FROM {table} ORDER BY id')
                results.append(_success(rows))
                assert [event['value_hex'] for event in rows if event['tag'] == 'D'] == [['32', None]], rows
                _success(copy_cases.query(client, f'DROP TABLE {table}'))
            assert results[0] == results[1], results
            exact += 1

        for client in clients:
            _success(copy_cases.query(client,
                'CREATE TABLE default_prefix (id int, value timestamp DEFAULT 40000::int2::text::timestamp)'))
        observed = [_copy(client, 'default_prefix (id)', b'') for client in clients]
        results = [_failure(events) for events, _ in observed]
        assert results[0] == results[1] == ('22003', 'smallint out of range'), results
        assert [phase for _, phase in observed] == ['Start', 'Start'], observed
        phases.append({'sql': 'COPY default_prefix (id) with no rows', 'reference': observed[0][1], 'squeal': observed[1][1]})
        failures += 1
        observed = [_copy(client, 'default_prefix (id, value)', b'1\t\\N\n') for client in clients]
        results = [_success(events) for events, _ in observed]
        assert results[0] == results[1], results
        exact += 1
        results = []
        for client in clients:
            rows = copy_cases.query(client, 'SELECT id::text, value::text FROM default_prefix ORDER BY id')
            results.append(_success(rows))
            assert [event['value_hex'] for event in rows if event['tag'] == 'D'] == [['31', None]], rows
            _success(copy_cases.query(client, 'DROP TABLE default_prefix'))
        assert results[0] == results[1], results
        exact += 1

        for client in clients:
            _success(copy_cases.query(client, 'BEGIN'))
            _success(copy_cases.query(client, 'INSERT INTO default_bad VALUES (3, NULL, NULL)'))
            result = copy_cases.query(client, 'INSERT INTO default_bad DEFAULT VALUES')
            assert _failure(result) == ('22001', 'value too long for type character varying(2)'), result
            assert copy_cases.error_code(copy_cases.query(client, 'SELECT 1')) == '25P02'
            _success(copy_cases.query(client, 'ROLLBACK'))
        rows = [_bad_rows(client) for client in clients]
        assert rows[0] == rows[1], rows
        failures += 1
        exact += 1

        for sql, code in [
                ("CREATE TABLE default_invalid (value int DEFAULT 'bad')", '22P02'),
                ('CREATE TABLE default_invalid (value int DEFAULT 1 DEFAULT 2)', '42601'),
        ]:
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == code and results[0] == results[1], (sql, results)
            for client in clients:
                assert copy_cases.error_code(copy_cases.query(client, 'SELECT * FROM default_invalid')) == '42P01'
            failures += 1

        for sql in ['INSERT INTO default_bad VALUES ()',
                    'INSERT INTO default_bad (id) DEFAULT VALUES',
                    'SELECT DEFAULT', 'SELECT DEFAULT::int',
                    'INSERT INTO default_bad (id) VALUES (COALESCE(DEFAULT,1))',
                    'INSERT INTO default_bad (id) VALUES (DEFAULT::int)']:
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == '42601' and results[0] == results[1], (sql, results)
            failures += 1

        for client in clients:
            _success(copy_cases.query(client, 'CREATE TABLE default_null (id int NOT NULL DEFAULT NULL)'))
        results = [_failure(copy_cases.query(client, 'INSERT INTO default_null DEFAULT VALUES')) for client in clients]
        assert results[0][0] == '23502' and results[0] == results[1], results
        failures += 1
        for client in clients:
            _success(copy_cases.query(client, 'CREATE TABLE default_overflow (id int DEFAULT 2147483648::int)'))
            _success(copy_cases.query(client, 'INSERT INTO default_overflow VALUES (1), (NULL)'))
        results = [_failure(copy_cases.query(client, 'INSERT INTO default_overflow DEFAULT VALUES')) for client in clients]
        assert results[0] == results[1] == ('22003', 'integer out of range'), results
        failures += 1
        rows = []
        for client in clients:
            result = copy_cases.query(client, 'SELECT id::text FROM default_overflow ORDER BY id')
            _success(result)
            assert [event['value_hex'] for event in result if event['tag'] == 'D'] == [['31'], [None]], result
            rows.append(copy_cases.frames(result))
            _success(copy_cases.query(client, 'DROP TABLE default_overflow'))
        assert rows[0] == rows[1], rows
        exact += 1
        for client in clients:
            _success(copy_cases.query(client, 'INSERT INTO default_null VALUES (1)'))
            _success(copy_cases.query(client, 'DROP TABLE default_null'))
            _success(copy_cases.query(client, 'DROP TABLE default_bad'))
    finally:
        for client in clients:
            client.close()
    print(f'{exact} default success/readback conversations matched exactly; {failures} default/constraint failures matched SQLSTATE and primary message (not full diagnostics or error-phase parity).')
    print(f'Default coercion failure phases: {phases!r}')
