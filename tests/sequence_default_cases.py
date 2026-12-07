"""Stored nextval defaults, allocation order, dependencies and failed writes."""
import socket

from extended_protocol_reference import Client
import copy_cases
from sequence_value_cases import named_bind, named_parse


QUERIES = [
    'CREATE SEQUENCE sd_basic START 10',
    "CREATE TABLE sd_basic_rows (id bigint DEFAULT nextval('sd_basic'), label text DEFAULT 'seed')",
    'INSERT INTO sd_basic_rows DEFAULT VALUES',
    "INSERT INTO sd_basic_rows (label) VALUES ('a'), ('b')",
    "INSERT INTO sd_basic_rows VALUES (DEFAULT, 'c'), (NULL, 'null'), (70, 'explicit')",
    "INSERT INTO sd_basic_rows (id) VALUES (DEFAULT)",
    'SELECT * FROM sd_basic_rows ORDER BY id',
    "SELECT nextval('sd_basic')",
    'DROP TABLE sd_basic_rows', 'DROP SEQUENCE sd_basic',
    'CREATE SEQUENCE sd_columns',
    "CREATE TABLE sd_column_rows (a bigint DEFAULT pg_catalog.nextval('public.sd_columns'), b int DEFAULT nextval('sd_columns'))",
    'INSERT INTO sd_column_rows (b, a) VALUES (DEFAULT, DEFAULT), (DEFAULT, DEFAULT)',
    'INSERT INTO sd_column_rows (a) VALUES (NULL)',
    'SELECT * FROM sd_column_rows ORDER BY b',
    'DROP TABLE sd_column_rows', 'DROP SEQUENCE sd_columns',
    'CREATE TABLE sd_null_rows (id bigint DEFAULT pg_catalog.nextval(NULL))',
    'INSERT INTO sd_null_rows DEFAULT VALUES',
    'INSERT INTO sd_null_rows VALUES (DEFAULT), (7)',
    'SELECT * FROM sd_null_rows ORDER BY id', 'DROP TABLE sd_null_rows',
]

SCRIPTS = [
    'CREATE SEQUENCE sd_transaction START 7;\n'
    "CREATE TABLE sd_transaction_rows (id bigint DEFAULT nextval('sd_transaction'));\n"
    'BEGIN; INSERT INTO sd_transaction_rows DEFAULT VALUES; ROLLBACK;\n'
    'INSERT INTO sd_transaction_rows DEFAULT VALUES; SELECT * FROM sd_transaction_rows;\n'
    'BEGIN; DROP TABLE sd_transaction_rows; DROP SEQUENCE sd_transaction;\n'
    'CREATE SEQUENCE sd_transaction START 90;\n'
    "CREATE TABLE sd_transaction_rows (id bigint DEFAULT nextval('sd_transaction'));\n"
    'INSERT INTO sd_transaction_rows DEFAULT VALUES; ROLLBACK;\n'
    'INSERT INTO sd_transaction_rows DEFAULT VALUES; SELECT * FROM sd_transaction_rows ORDER BY id;\n'
    'DROP TABLE sd_transaction_rows; DROP SEQUENCE sd_transaction;\n'
    'BEGIN; CREATE SEQUENCE sd_provisional START 11;\n'
    "CREATE TABLE sd_provisional_rows (id bigint DEFAULT nextval('sd_provisional'));\n"
    'INSERT INTO sd_provisional_rows DEFAULT VALUES; COMMIT;\n'
    'INSERT INTO sd_provisional_rows DEFAULT VALUES; SELECT * FROM sd_provisional_rows ORDER BY id;\n'
    'DROP TABLE sd_provisional_rows; DROP SEQUENCE sd_provisional;\n',
    'CREATE SEQUENCE sd_copy;\n'
    "CREATE TABLE sd_copy_rows (id bigint DEFAULT nextval('sd_copy'), label text);\n"
    'COPY sd_copy_rows (id, label) FROM stdin;\n50\texplicit\n\\N\tnull\n\\.\n'
    'SELECT * FROM sd_copy_rows ORDER BY id;\n'
    "SELECT nextval('sd_copy'); DROP TABLE sd_copy_rows; DROP SEQUENCE sd_copy;\n",
]


def success(events):
    assert copy_cases.error_code(events) is None, events
    return copy_cases.frames(events)


def failure(events):
    errors = [event for event in events if event['tag'] == 'E']
    assert len(errors) == 1, events
    return errors[0]['fields']['C'], errors[0]['fields']['M']


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = 0
    errors = 0

    def query(sql):
        nonlocal exact
        results = [success(copy_cases.query(client, sql)) for client in clients]
        assert results[0] == results[1], (sql, results)
        exact += 1

    def error(sql, code, primary=True):
        nonlocal errors
        results = [failure(copy_cases.query(client, sql)) for client in clients]
        assert results[0][0] == results[1][0] == code, (sql, results)
        if primary:
            assert results[0] == results[1], (sql, results)
            errors += 1

    def operation(fn):
        nonlocal exact
        results = [success(fn(client)) for client in clients]
        assert results[0] == results[1], results
        exact += 1

    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        query('CREATE SEQUENCE sd_failure')
        query("CREATE TABLE sd_failure_rows (id bigint DEFAULT nextval('sd_failure'), val int NOT NULL)")
        error("SELECT currval('sd_failure')", '55000')
        error('INSERT INTO sd_failure_rows (val) VALUES (1), (NULL), (3)', '23502')
        query("SELECT currval('sd_failure')")
        query('SELECT COALESCE(id, NULL), COALESCE(val, NULL) FROM sd_failure_rows')
        query('INSERT INTO sd_failure_rows (val) VALUES (4)')
        query('SELECT COALESCE(id, NULL), COALESCE(val, NULL) FROM sd_failure_rows')
        query('BEGIN')
        error('INSERT INTO sd_failure_rows (val) VALUES (NULL)', '23502')
        error("SELECT currval('sd_failure')", '25P02')
        query('ROLLBACK')
        query("SELECT currval('sd_failure')")
        query('SELECT COALESCE(id, NULL), COALESCE(val, NULL) FROM sd_failure_rows')
        error('DROP SEQUENCE sd_failure', '2BP01', primary=False)
        query('INSERT INTO sd_failure_rows (id, val) VALUES (NULL, 5)')
        query("SELECT currval('sd_failure')")
        query('DROP TABLE sd_failure_rows')
        query('DROP SEQUENCE sd_failure')

        query('CREATE SEQUENCE sd_overflow START 32767')
        query("CREATE TABLE sd_overflow_rows (id smallint DEFAULT nextval('sd_overflow'))")
        error('INSERT INTO sd_overflow_rows VALUES (DEFAULT), (DEFAULT), (DEFAULT)', '22003')
        query("SELECT currval('sd_overflow')")
        query('SELECT COALESCE(id, NULL) FROM sd_overflow_rows')
        query('INSERT INTO sd_overflow_rows VALUES (NULL), (20)')
        query("SELECT currval('sd_overflow')")
        query('SELECT COALESCE(id, NULL) FROM sd_overflow_rows ORDER BY id')
        query('DROP TABLE sd_overflow_rows')
        query('DROP SEQUENCE sd_overflow')

        # Immutable supplied values are checked before evaluating volatile defaults.
        query('CREATE SEQUENCE sd_immutable')
        query("CREATE TABLE sd_immutable_rows (id bigint DEFAULT nextval('sd_immutable'), val smallint)")
        error('INSERT INTO sd_immutable_rows (val) VALUES (32768)', '22003')
        error("SELECT currval('sd_immutable')", '55000')
        query("SELECT nextval('sd_immutable')")
        query('DROP TABLE sd_immutable_rows')
        query('DROP SEQUENCE sd_immutable')

        query('CREATE SEQUENCE sd_stable')
        query("CREATE TABLE sd_stable_rows (id bigint DEFAULT nextval('sd_stable'), stamp timestamp)")
        error("INSERT INTO sd_stable_rows (stamp) VALUES (''::text::timestamp)", '22007')
        query("SELECT currval('sd_stable')")
        query('SELECT COALESCE(id, NULL) FROM sd_stable_rows')
        query('DROP TABLE sd_stable_rows')
        query('DROP SEQUENCE sd_stable')

        query('CREATE SEQUENCE sd_prepared START 30')
        query("CREATE TABLE sd_prepared_rows (id bigint DEFAULT nextval('sd_prepared'), val int NOT NULL)")
        operation(lambda client: named_parse(client, 'sd_insert', 'INSERT INTO sd_prepared_rows (val) VALUES (7)'))
        operation(lambda client: named_bind(client, 'sd_insert'))
        operation(lambda client: client.describe('P'))
        operation(lambda client: client.sync())
        error("SELECT currval('sd_prepared')", '55000')
        for _ in range(2):
            operation(lambda client: named_bind(client, 'sd_insert'))
            operation(lambda client: client.execute())
            operation(lambda client: client.sync())
        query('SELECT COALESCE(id, NULL), COALESCE(val, NULL) FROM sd_prepared_rows ORDER BY id')
        query("SELECT currval('sd_prepared')")
        # The normal inferred parameter path must also preserve deferred defaults.
        operation(lambda client: client.parse('INSERT INTO sd_prepared_rows (val) VALUES ($1)', [23]))
        operation(lambda client: client.bind([b'8']))
        operation(lambda client: client.execute())
        operation(lambda client: client.sync())
        query('SELECT COALESCE(id, NULL), COALESCE(val, NULL) FROM sd_prepared_rows ORDER BY id')

        # Custom and generic PostgreSQL plans can fold parameter coercions at
        # different times. Squeal rejects this shape before side effects.
        events = clients[1].parse('INSERT INTO sd_prepared_rows (val) VALUES ($1)', [20])
        if copy_cases.error_code(events) is None:
            events = clients[1].bind([b'8'])
        if copy_cases.error_code(events) is None:
            events = clients[1].execute()
        assert copy_cases.error_code(events) == '0A000', events
        clients[1].sync()
        query("SELECT currval('sd_prepared')")

        # COPY conversion currently precedes row execution. Omitted volatile
        # defaults are explicitly rejected, without claiming PostgreSQL parity.
        clients[1].send('Q', b'COPY sd_prepared_rows (val) FROM STDIN\0')
        events = clients[1].read_until({'G', 'E'})
        assert copy_cases.error_code(events) == '0A000', events
        clients[1].read_until({'Z'})
        query("SELECT currval('sd_prepared')")
        query('DROP TABLE sd_prepared_rows')
        query('DROP SEQUENCE sd_prepared')

        error("CREATE TABLE sd_missing_rows (id bigint DEFAULT nextval('sd_missing'))", '42P01')
        query('CREATE TABLE sd_missing_rows (id bigint)')
        query('DROP TABLE sd_missing_rows')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} sequence-default conversations matched exactly; {errors} failures matched SQLSTATE and primary message; one dependency failure matched SQLSTATE only. COPY omission and parameter-coercion rejections checked separately without parity credit.')
