"""Post-creation defaults: real reference results, atomic metadata and dependencies."""
import socket
from extended_protocol_reference import Client
import copy_cases
from sequence_default_cases import success, failure

QUERIES = [
    'CREATE TABLE ad_rows (id int, label text DEFAULT \'old\')',
    'INSERT INTO ad_rows VALUES (1, DEFAULT)',
    "ALTER TABLE ONLY public.ad_rows ALTER COLUMN label SET DEFAULT 'new'",
    'INSERT INTO ad_rows (id) VALUES (2)',
    'ALTER TABLE ad_rows ALTER label DROP DEFAULT',
    'ALTER TABLE ad_rows ALTER COLUMN label DROP DEFAULT',
    'INSERT INTO ad_rows (id) VALUES (3)',
    'SELECT * FROM ad_rows ORDER BY id',
    'DROP TABLE ad_rows',
    'CREATE TABLE ad_types (a int[], j jsonb, v varchar(2))',
    "ALTER TABLE ad_types ALTER a SET DEFAULT '{1,NULL}'::int[]",
    "ALTER TABLE ad_types ALTER j SET DEFAULT '{\"a\":1}'::jsonb",
    "ALTER TABLE ad_types ALTER v SET DEFAULT 'ok'",
    'INSERT INTO ad_types DEFAULT VALUES',
    'SELECT * FROM ad_types',
    'DROP TABLE ad_types',
]

SCRIPTS = [
    'CREATE TABLE ad_tx (id int DEFAULT 1);\n'
    'INSERT INTO ad_tx DEFAULT VALUES;\n'
    'BEGIN; ALTER TABLE ad_tx ALTER id SET DEFAULT 2; INSERT INTO ad_tx DEFAULT VALUES; ROLLBACK;\n'
    'INSERT INTO ad_tx DEFAULT VALUES; SELECT * FROM ad_tx;\n'
    'BEGIN; ALTER TABLE ad_tx ALTER id DROP DEFAULT; COMMIT;\n'
    'INSERT INTO ad_tx DEFAULT VALUES; SELECT * FROM ad_tx ORDER BY id;\n'
    'DROP TABLE ad_tx;\n',
]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = errors = 0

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
        query('CREATE SEQUENCE ad_first START 10')
        query('CREATE SEQUENCE ad_second START 20')
        query('CREATE TABLE ad_generated (id int)')
        # Parse and Bind must not install metadata or consume a sequence value.
        operation(lambda client: client.parse("ALTER TABLE ad_generated ALTER id SET DEFAULT nextval('ad_first')", []))
        operation(lambda client: client.bind([]))
        operation(lambda client: client.execute())
        operation(lambda client: client.sync())
        error("SELECT currval('ad_first')", '55000')
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM ad_generated')
        error("ALTER TABLE ad_generated ALTER id SET DEFAULT 'bad'", '22P02')
        error('DROP SEQUENCE ad_first', '2BP01', primary=False)
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('BEGIN')
        query("ALTER TABLE ad_generated ALTER id SET DEFAULT nextval('ad_second')")
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('ROLLBACK')
        error('DROP SEQUENCE ad_first', '2BP01', primary=False)
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query("SELECT currval('ad_second')")
        query('SELECT COALESCE(id, NULL) FROM ad_generated ORDER BY id')
        query("ALTER TABLE ad_generated ALTER id SET DEFAULT nextval('ad_second')")
        query('DROP SEQUENCE ad_first')
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM ad_generated ORDER BY id')
        query('ALTER TABLE ad_generated ALTER id DROP DEFAULT')
        query('DROP SEQUENCE ad_second')
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM ad_generated ORDER BY id')
        error('ALTER TABLE ad_generated ALTER missing DROP DEFAULT', '42703')
        error('ALTER TABLE ad_missing ALTER id DROP DEFAULT', '42P01')
        query('BEGIN')
        query('ALTER TABLE ad_generated ALTER id SET DEFAULT 99')
        error("ALTER TABLE ad_generated ALTER id SET DEFAULT 'bad'", '22P02')
        error('INSERT INTO ad_generated DEFAULT VALUES', '25P02')
        query('ROLLBACK')
        query('INSERT INTO ad_generated DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM ad_generated ORDER BY id')
        query('DROP TABLE ad_generated')

        query('CREATE TABLE ad_deferred (v varchar(2), n int NOT NULL)')
        query("ALTER TABLE ad_deferred ALTER v SET DEFAULT 'long'")
        error('INSERT INTO ad_deferred (n) VALUES (1)', '22001')
        query("ALTER TABLE ad_deferred ALTER v SET DEFAULT 'ok'")
        error('INSERT INTO ad_deferred DEFAULT VALUES', '23502')
        query('ALTER TABLE ad_deferred ALTER n SET DEFAULT 7')
        query('INSERT INTO ad_deferred DEFAULT VALUES')
        query('SELECT COALESCE(v::text, NULL), COALESCE(n, NULL) FROM ad_deferred')
        query('ALTER TABLE ad_deferred ALTER n SET DEFAULT NULL')
        error('INSERT INTO ad_deferred DEFAULT VALUES', '23502')
        query('DROP TABLE ad_deferred')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} ALTER DEFAULT conversations matched exactly; {errors} expected failures matched SQLSTATE (dependency messages excluded).')
