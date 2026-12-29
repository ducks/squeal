"""Catalog-aware relation OIDs; user-assigned OID numbers are not cross-engine fixtures."""
import socket
import struct
from extended_protocol_reference import Client
import copy_cases
from sequence_default_cases import success, failure
from sequence_value_cases import named_parse

QUERIES = [f"SELECT '{value}'::regclass" for value in [
    '-', '0', '1247', '3541', '4294967295', '01247', 'pg_type', 'pg_catalog.pg_range',
    'PG_TYPE', ' pg_catalog . pg_type ', '"pg_catalog"."pg_type"',
    '4294967296', '-1', '+1247', ' 1247 ', 'missing_regclass', 'public.pg_type',
    'missing_schema.missing_relation', '', ' ', 'pg_catalog.', '"pg_type',
]] + [
    "SELECT oid, typname, typinput::oid FROM pg_type WHERE typname = 'regclass'",
    "SELECT regclassin('pg_type'), regclassin(NULL)",
    "SELECT NULL::regclass, 'pg_type'::regclass::oid, 'pg_type'::regclass::text",
    'SELECT 1247::int::regclass, 3541::bigint::regclass, 1247::oid::regclass',
    "SELECT (-1)::int::regclass, '4294967295'::regclass::int, '4294967295'::regclass::bigint",
    'SELECT (-1)::bigint::regclass',
    'SELECT 4294967296::bigint::regclass',
    "SELECT 'pg_type'::text::regclass, 'pg_range'::name::regclass",
    "SELECT 'pg_type'::regclass = 1247::oid, 'pg_type'::regclass < 'pg_range'::regclass",
    "SELECT 'pg_type'::regclass IN (1247::oid, 3541::oid)",
    "SELECT COALESCE(NULL::regclass, 'pg_type'::regclass)",
    "SELECT NULLIF('pg_type'::regclass, 'pg_type'::regclass)",
    'CREATE TABLE rc_named (id int)',
    "SELECT 'rc_named'::regclass, 'public.rc_named'::regclass::text",
    'CREATE TABLE "RC.Target" (id int)',
    "SELECT '\"RC.Target\"'::regclass, 'public.\"RC.Target\"'::regclass::text",
    'CREATE TABLE rc_stored (id int, ref regclass)',
    "INSERT INTO rc_stored VALUES (1,'pg_type'::regclass), (2,'rc_named'::regclass), (3,'4294967295'::regclass), (4,NULL)",
    'SELECT id, ref FROM rc_stored ORDER BY id',
    'DROP TABLE rc_stored', 'DROP TABLE "RC.Target"', 'DROP TABLE rc_named',
    'CREATE SEQUENCE rc_ids START 10',
    "CREATE TABLE rc_generated (id bigint DEFAULT nextval('public.rc_ids'::regclass))",
    'INSERT INTO rc_generated DEFAULT VALUES',
    "SELECT currval('rc_ids'::regclass)",
    "SELECT setval('rc_ids'::regclass, 20, false)",
    'INSERT INTO rc_generated DEFAULT VALUES',
    'SELECT * FROM rc_generated ORDER BY id',
    'DROP TABLE rc_generated', 'DROP SEQUENCE rc_ids',
]

SCRIPTS = [
    "CREATE SEQUENCE rc_tx_ids START 7;\n"
    "CREATE TABLE rc_tx (id bigint);\n"
    "ALTER TABLE rc_tx ALTER id SET DEFAULT nextval('public.rc_tx_ids'::regclass);\n"
    "BEGIN; INSERT INTO rc_tx DEFAULT VALUES; ROLLBACK;\n"
    "INSERT INTO rc_tx DEFAULT VALUES; SELECT * FROM rc_tx;\n"
    "BEGIN; ALTER TABLE rc_tx ALTER id DROP DEFAULT; ROLLBACK;\n"
    "INSERT INTO rc_tx DEFAULT VALUES; SELECT * FROM rc_tx ORDER BY id;\n"
    "DROP TABLE rc_tx; DROP SEQUENCE rc_tx_ids;\n",
]


def decoded_rows(events):
    return [[None if value is None else bytes.fromhex(value).decode()
             for value in event['value_hex']] for event in events if event['tag'] == 'D']


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = errors = parameter_cases = identity_checks = 0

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

    def observe(client, sql, oids, values, formats, results):
        client.events.clear()
        for step in [lambda: client.parse(sql, oids), lambda: client.describe('S'),
                     lambda: client.bind(values, formats, results),
                     lambda: client.describe('P'), lambda: client.execute()]:
            if step()[-1]['tag'] == 'E':
                break
        client.sync()
        return [(e['tag'], e['fields']['C'] if e['tag'] == 'E' else e['body_hex'])
                for e in client.events if e['direction'] == 'backend']

    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        cases = []
        for value in [0, 1247, 3541, 4294967295]:
            for binary in [0, 1]:
                for result_binary in [0, 1]:
                    encoded = struct.pack('!I', value) if binary else str(value).encode()
                    cases.append(('SELECT $1', [2205], [encoded], [binary], [result_binary]))
        for value in [None, b'pg_type', b'pg_catalog.pg_range', b'-', b'missing_regclass', b'4294967296', b'"pg_type', b'bad\0name', b'\xff']:
            cases.append(('SELECT $1', [2205], [value], [0], [0]))
        for value in [None, b'', b'\0'*3, b'\0'*5]:
            cases.append(('SELECT $1', [2205], [value], [1], [1]))
        cases.extend([
            ("SELECT 'missing_regclass'::regclass", [], [], [], []),
            ('SELECT $1::regclass', [25], [b'pg_type'], [0], [0]),
            ('SELECT $1::regclass', [25], [b'missing_regclass'], [0], [0]),
            ("SELECT $1 = 'pg_type'::regclass", [2205], [b'1247'], [0], [0]),
        ])
        for case in cases:
            results = [observe(client, *case) for client in clients]
            assert results[0] == results[1], (case, results)
            parameter_cases += 1

        # Read each database's actual OID, then check lifecycle invariants locally.
        # OID allocation is not expected to match across independent servers.
        query('CREATE TABLE rc_lifecycle (id int)')
        query('CREATE TABLE rc_values (ref regclass)')
        oids = []
        for client in clients:
            events = copy_cases.query(client, "SELECT 'rc_lifecycle'::regclass::oid")
            success(events)
            oids.append(int(decoded_rows(events)[0][0]))
        query("INSERT INTO rc_values VALUES ('rc_lifecycle'::regclass)")
        query('SELECT COALESCE(ref, NULL) FROM rc_values')
        query('DROP TABLE rc_lifecycle')
        for client, oid in zip(clients, oids):
            events = copy_cases.query(client, 'SELECT ref::text FROM rc_values')
            success(events)
            assert decoded_rows(events) == [[str(oid)]], events
            identity_checks += 1
        query('CREATE TABLE rc_lifecycle (id int)')
        query("SELECT ref = 'rc_lifecycle'::regclass FROM rc_values")
        for client, old_oid in zip(clients, oids):
            events = copy_cases.query(client, "SELECT 'rc_lifecycle'::regclass::oid")
            success(events)
            assert int(decoded_rows(events)[0][0]) != old_oid, events
            # The old numeric value still represents the old, now absent object.
            events = copy_cases.query(client, f"SELECT '{old_oid}'::regclass::text")
            success(events)
            assert decoded_rows(events) == [[str(old_oid)]], events
            identity_checks += 1
        query('DROP TABLE rc_values')
        query('DROP TABLE rc_lifecycle')

        query('CREATE TABLE rc_wrong_kind (id int)')
        error("SELECT nextval('rc_wrong_kind'::regclass)", '42809')
        error("SELECT nextval('4294967295'::regclass)", 'XX000')
        error("SELECT nextval('-'::regclass)", 'XX000')
        query('SELECT nextval(NULL::regclass)')
        query('DROP TABLE rc_wrong_kind')
        query('CREATE SEQUENCE rc_dependency START 30')
        query('CREATE TABLE rc_dep_rows (id int)')
        query("ALTER TABLE rc_dep_rows ALTER id SET DEFAULT nextval('rc_dependency'::regclass)")
        error('DROP SEQUENCE rc_dependency', '2BP01', primary=False)
        query('BEGIN')
        query('ALTER TABLE rc_dep_rows ALTER id DROP DEFAULT')
        query('ROLLBACK')
        error('DROP SEQUENCE rc_dependency', '2BP01', primary=False)
        query('INSERT INTO rc_dep_rows DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM rc_dep_rows')
        query('DROP TABLE rc_dep_rows')
        query('DROP SEQUENCE rc_dependency')

        # PostgreSQL replans literal regclass constants after DROP; Squeal rejects
        # stale targets until reprepare. Keep that gap separate from exact checks.
        query('CREATE TABLE rc_prepared_target (id int)')
        for client in clients:
            success(named_parse(client, 'rc_literal', "SELECT 'rc_prepared_target'::regclass"))
            client.sync()
            success(named_parse(client, 'rc_in', "SELECT 1247::regclass IN ('pg_type','rc_prepared_target')"))
            client.sync()
            success(named_parse(client, 'rc_runtime', 'SELECT $1::text::regclass'))
            client.sync()

        def named_run(client, statement, values=()):
            client.events.clear()
            body = b'\0' + statement.encode() + b'\0' + struct.pack('!HH', 0, len(values))
            for value in values:
                body += struct.pack('!i', len(value)) + value
            body += struct.pack('!H', 0)
            client.send('B', body)
            client.send('H')
            bound = client.read_until({'2', 'E'})
            if bound[-1]['tag'] != 'E':
                client.execute()
            client.sync()
            return [e for e in client.events if e['direction'] == 'backend']

        query('DROP TABLE rc_prepared_target')
        for client, expected in zip(clients, ('42P01', '0A000')):
            actual = named_run(client, 'rc_in')
            assert copy_cases.error_code(actual) == expected, actual
        reference = named_run(clients[0], 'rc_literal')
        assert copy_cases.error_code(reference) == '42P01', reference
        actual = named_run(clients[1], 'rc_literal')
        assert copy_cases.error_code(actual) == '0A000', actual
        runtime = [named_run(client, 'rc_runtime', [b'rc_prepared_target']) for client in clients]
        assert all([e['tag'] for e in events] == ['2', 'E', 'Z'] for events in runtime), runtime
        assert all(copy_cases.error_code(events) == '42P01' for events in runtime), runtime
        query('CREATE TABLE rc_prepared_target (id int)')
        reference = named_run(clients[0], 'rc_literal')
        success(reference)
        assert decoded_rows(reference) == [['rc_prepared_target']], reference
        actual = named_run(clients[1], 'rc_literal')
        assert copy_cases.error_code(actual) == '0A000', actual
        runtime = [success(named_run(client, 'rc_runtime', [b'rc_prepared_target'])) for client in clients]
        assert runtime[0] == runtime[1], runtime
        success(named_parse(clients[1], 'rc_reprepared', "SELECT 'rc_prepared_target'::regclass"))
        clients[1].sync()
        actual = named_run(clients[1], 'rc_reprepared')
        success(actual)
        assert decoded_rows(actual) == [['rc_prepared_target']], actual
        identity_checks += 2
        query('DROP TABLE rc_prepared_target')

        # Separate unsupported checks: no PostgreSQL parity credit is assigned.
        query('CREATE SEQUENCE rc_runtime_sequence START 50')
        query("SELECT nextval('rc_runtime_sequence'::regclass)")
        query('CREATE TABLE rc_runtime_defaults (id int DEFAULT 7, label text DEFAULT \'original\')')
        for sql in [
            "SELECT nextval('rc_runtime_sequence'::text::regclass)",
            "ALTER TABLE rc_runtime_defaults ALTER id SET DEFAULT nextval('rc_runtime_sequence'::text::regclass)",
            "CREATE TABLE rc_rejected_create (id int DEFAULT nextval('rc_runtime_sequence'::text::regclass))",
            "ALTER TABLE rc_runtime_defaults ALTER label SET DEFAULT ('pg_type'::regclass::text)",
            "CREATE TABLE rc_rejected_create (label text DEFAULT ('pg_type'::regclass::text))",
        ]:
            events = copy_cases.query(clients[1], sql)
            assert copy_cases.error_code(events) == '0A000', (sql, events)
        # Failed DDL leaves the original defaults and namespace intact. Failed
        # runtime casts must not consume a sequence value or install dependencies.
        query('CREATE TABLE rc_rejected_create (id int)')
        query('INSERT INTO rc_runtime_defaults DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL), COALESCE(label, NULL) FROM rc_runtime_defaults')
        query("SELECT currval('rc_runtime_sequence'::regclass)")
        query("SELECT nextval('rc_runtime_sequence'::regclass)")
        query('DROP SEQUENCE rc_runtime_sequence')
        query('DROP TABLE rc_rejected_create')
        query('DROP TABLE rc_runtime_defaults')
        query('CREATE TABLE rc_bounds (ref regclass)')
        for sql in [
            "INSERT INTO rc_bounds VALUES ('pg_type')",
            "ALTER TABLE rc_bounds ALTER ref SET DEFAULT 'pg_type'::regclass",
        ]:
            events = copy_cases.query(clients[1], sql)
            assert copy_cases.error_code(events) == '0A000', (sql, events)
        clients[1].send('Q', b'COPY rc_bounds FROM STDIN\0')
        events = clients[1].read_until({'G', 'E'})
        assert copy_cases.error_code(events) == '0A000', events
        clients[1].read_until({'Z'})
        query('DROP TABLE rc_bounds')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} regclass conversations matched exactly; {parameter_cases} parameter/error-phase conversations matched; {errors} expected SQLSTATE checks; {identity_checks} per-engine identity lifecycle checks. Prepared stale-literal rejection and unsupported defaults, implicit assignment and COPY checked separately.')
