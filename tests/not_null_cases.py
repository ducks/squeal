"""NOT NULL enforcement with real PostgreSQL writes and transaction boundaries."""
import socket

from extended_protocol_reference import Client
import copy_cases


QUERIES = [
    'CREATE TABLE nn_values (id int NOT NULL, required text NOT NULL, note text NULL)',
    "INSERT INTO nn_values VALUES (1, 'first', NULL), (2, '', 'present')",
    "INSERT INTO nn_values (id, required) VALUES (3, 'omitted nullable column')",
    'SELECT * FROM nn_values ORDER BY id',
    'DROP TABLE nn_values',
    'CREATE TABLE nn_explicit_nullable (id int NULL, label text)',
    'INSERT INTO nn_explicit_nullable (id) VALUES (NULL), (1)',
    'SELECT * FROM nn_explicit_nullable ORDER BY id',
    'DROP TABLE nn_explicit_nullable',
    'CREATE TABLE nn_nested (document jsonb NOT NULL, items int[] NOT NULL, flag bool NOT NULL)',
    "INSERT INTO nn_nested VALUES ('null', '{NULL}', false), ('{}', '{}', true)",
    'SELECT * FROM nn_nested ORDER BY flag',
    'DROP TABLE nn_nested',
]

SCRIPTS = [
    'CREATE TABLE nn_transaction (id int NOT NULL, label text NULL);\n'
    "BEGIN; INSERT INTO nn_transaction VALUES (1, 'rolled back'); ROLLBACK;\n"
    'SELECT * FROM nn_transaction;\n'
    'BEGIN; INSERT INTO nn_transaction VALUES (2, NULL); COMMIT;\n'
    'SELECT * FROM nn_transaction;\nDROP TABLE nn_transaction;\n',
    'CREATE TABLE nn_copy_script (id int NOT NULL, required text NOT NULL, note text NULL);\n'
    'COPY nn_copy_script (id, required) FROM stdin;\n'
    '1\tone\n2\t\n\\.\n'
    'SELECT * FROM nn_copy_script ORDER BY id;\nDROP TABLE nn_copy_script;\n',
]


def _success(events):
    assert copy_cases.error_code(events) is None, events
    return copy_cases.frames(events)


def _failure(events):
    errors = [event for event in events if event['tag'] == 'E']
    assert len(errors) == 1, events
    fields = errors[0]['fields']
    return fields['C'], fields['M']


def _not_null_failure(events, column):
    result = _failure(events)
    expected = ('23502', f'null value in column "{column}" of relation "nn_guard" violates not-null constraint')
    assert result == expected, (result, expected, events)
    return result


def _rows(client):
    result = copy_cases.query(client,
        'SELECT COALESCE(id, NULL), COALESCE(required, NULL), COALESCE(note, NULL) FROM nn_guard ORDER BY id')
    _success(result)
    rows = [event['value_hex'] for event in result if event['tag'] == 'D']
    assert rows == [['31', '73656564', None], ['32', '', None]], rows
    return copy_cases.frames(result)


def _prepared_failure(client, sql, values, oids, column, status='I'):
    # The declaration and parameters are valid. Enforcement belongs to execution,
    # after successful Parse and Bind, including a NULL parameter value.
    _success(client.parse(sql, oids))
    _success(client.describe('S'))
    _success(client.bind(values))
    result = _not_null_failure(client.execute(), column)
    ready = client.sync()
    assert ready[-1]['tag'] == 'Z' and ready[-1]['status'] == status, ready
    return result


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = 0
    failures = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            _success(copy_cases.query(client,
                'CREATE TABLE nn_guard (id int NOT NULL, required text NOT NULL, note text NULL)'))
            _success(copy_cases.query(client, "INSERT INTO nn_guard VALUES (1, 'seed', NULL)"))

        conversations = []
        for client in clients:
            client.events.clear()
            _success(client.parse('INSERT INTO nn_guard VALUES ($1, $2, $3)', [23, 25, 25]))
            _success(client.describe('S'))
            _success(client.bind([b'2', b'', None]))
            _success(client.describe('P'))
            _success(client.execute())
            _success(client.sync())
            conversations.append([(event['tag'], event['body_hex']) for event in client.events
                                  if event['direction'] == 'backend'])
        assert conversations[0] == conversations[1], conversations
        exact += 1

        simple_failures = [
            ("INSERT INTO nn_guard VALUES (NULL, 'bad', NULL)", 'id'),
            ('INSERT INTO nn_guard VALUES (3, NULL, NULL)', 'required'),
            ("INSERT INTO nn_guard (required) VALUES ('missing id')", 'id'),
            ('INSERT INTO nn_guard (id) VALUES (3)', 'required'),
            ("INSERT INTO nn_guard VALUES (3, 'would insert', NULL), (4, NULL, 'bad')", 'required'),
            ("INSERT INTO nn_guard (id, required) VALUES (3, 'would insert'), (NULL, 'bad')", 'id'),
        ]
        for sql, column in simple_failures:
            errors = [_not_null_failure(copy_cases.query(client, sql), column) for client in clients]
            assert errors[0] == errors[1], (sql, errors)
            results = [_rows(client) for client in clients]
            assert results[0] == results[1], results
            failures += 1
            exact += 1

        prepared_failures = [
            ('INSERT INTO nn_guard (id, required) VALUES ($1, $2)', [None, b'bad'], [23, 25], 'id'),
            ('INSERT INTO nn_guard (id, required) VALUES ($1, $2)', [b'3', None], [23, 25], 'required'),
            ('INSERT INTO nn_guard (id, required) VALUES ($1, $2), ($3, $4)',
             [b'3', b'would insert', b'4', None], [23, 25, 23, 25], 'required'),
        ]
        for sql, values, oids, column in prepared_failures:
            errors = [_prepared_failure(client, sql, values, oids, column) for client in clients]
            assert errors[0] == errors[1], (sql, errors)
            results = [_rows(client) for client in clients]
            assert results[0] == results[1], results
            failures += 1
            exact += 1

        for declarations in ['NULL NOT NULL', 'NOT NULL NULL']:
            sql = f'CREATE TABLE nn_conflict (value int {declarations})'
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == '42601' and results[0] == results[1], (sql, results)
            for client in clients:
                assert copy_cases.error_code(copy_cases.query(client, 'SELECT * FROM nn_conflict')) == '42P01'
            failures += 1

        for client in clients:
            _success(copy_cases.query(client, 'BEGIN'))
            _success(copy_cases.query(client, "INSERT INTO nn_guard (id, required) VALUES (3, 'transactional')"))
            _prepared_failure(client, 'INSERT INTO nn_guard (id, required) VALUES ($1, $2)',
                              [b'4', None], [23, 25], 'required', status='E')
            assert copy_cases.error_code(copy_cases.query(client, 'SELECT 1')) == '25P02'
            _success(copy_cases.query(client, 'ROLLBACK'))
        results = [_rows(client) for client in clients]
        assert results[0] == results[1], results
        failures += 1
        exact += 1

        copy_failures = [
            ('nn_guard (id, required, note)', b'3\tfirst\t\\N\n4\t\\N\tbad\n', 'required'),
            ('nn_guard (id, required)', b'3\tfirst\n\\N\tbad\n', 'id'),
            ('nn_guard (id, note)', b'3\tomitted required\n', 'required'),
            ('nn_guard (required)', b'omitted id\n', 'id'),
        ]
        for table, data, column in copy_failures:
            errors = [_not_null_failure(copy_cases.copy(client, table, data, chunk=3), column) for client in clients]
            assert errors[0] == errors[1], (table, errors)
            results = [_rows(client) for client in clients]
            assert results[0] == results[1], results
            failures += 1
            exact += 1

        results = [_success(copy_cases.copy(client, 'nn_guard (id, note)', b'')) for client in clients]
        assert results[0] == results[1], results
        exact += 1
        for client in clients:
            _success(copy_cases.query(client, 'BEGIN'))
            _success(copy_cases.query(client, "INSERT INTO nn_guard (id, required) VALUES (3, 'transactional')"))
            _not_null_failure(copy_cases.copy(client, 'nn_guard (id, required)', b'4\tfirst\n5\t\\N\n'), 'required')
            assert copy_cases.error_code(copy_cases.query(client, 'SELECT 1')) == '25P02'
            _success(copy_cases.query(client, 'ROLLBACK'))
        results = [_rows(client) for client in clients]
        assert results[0] == results[1], results
        failures += 1
        exact += 1
        for client in clients:
            _success(copy_cases.query(client, 'DROP TABLE nn_guard'))
    finally:
        for client in clients:
            client.close()
    print(f'{exact} NOT NULL success/readback conversations matched exactly; {failures} constraint/declaration failures matched SQLSTATE and primary message with atomicity and transaction-abort checks (not full diagnostic parity).')
