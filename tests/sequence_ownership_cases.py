"""Real sequence ownership, independent default dependencies and atomic owner drops."""
import socket
from extended_protocol_reference import Client
import copy_cases
from sequence_default_cases import success, failure

QUERIES = [
    'CREATE TABLE so_basic (id int)',
    'CREATE SEQUENCE so_basic_ids START 10',
    'ALTER SEQUENCE public.so_basic_ids OWNED BY public.so_basic.id',
    "ALTER TABLE so_basic ALTER id SET DEFAULT nextval('so_basic_ids')",
    'INSERT INTO so_basic DEFAULT VALUES',
    'SELECT * FROM so_basic',
    'DROP TABLE so_basic',
    'CREATE SEQUENCE so_basic_ids START 40',
    "SELECT nextval('so_basic_ids')",
    'DROP SEQUENCE so_basic_ids',
    'CREATE TABLE so_text_owner (label text)',
    'CREATE SEQUENCE so_detached',
    'ALTER SEQUENCE so_detached OWNED BY so_text_owner.label',
    'ALTER SEQUENCE so_detached OWNED BY NONE',
    'ALTER SEQUENCE so_detached OWNED BY NONE',
    'DROP TABLE so_text_owner',
    "SELECT nextval('so_detached')",
    'DROP SEQUENCE so_detached',
    'CREATE TABLE "SO.Owner" ("ID.Column" int)',
    'CREATE SEQUENCE "SO.Sequence"',
    'ALTER SEQUENCE "SO.Sequence" OWNED BY public."SO.Owner"."ID.Column"',
    'DROP TABLE "SO.Owner"',
    'CREATE SEQUENCE "SO.Sequence"',
    'DROP SEQUENCE "SO.Sequence"',
]

SCRIPTS = [
    'CREATE TABLE so_tx_a (id int); CREATE TABLE so_tx_b (id int);\n'
    'CREATE SEQUENCE so_tx_ids START 10;\n'
    'ALTER SEQUENCE so_tx_ids OWNED BY so_tx_a.id;\n'
    'BEGIN; ALTER SEQUENCE so_tx_ids OWNED BY so_tx_b.id; ROLLBACK;\n'
    'DROP TABLE so_tx_b; SELECT nextval(\'so_tx_ids\');\n'
    'BEGIN; DROP TABLE so_tx_a; ROLLBACK;\n'
    'SELECT nextval(\'so_tx_ids\');\n'
    'BEGIN; ALTER SEQUENCE so_tx_ids OWNED BY NONE; COMMIT;\n'
    'DROP TABLE so_tx_a; SELECT nextval(\'so_tx_ids\'); DROP SEQUENCE so_tx_ids;\n',
]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = errors = primary_checks = 0

    def query(sql):
        nonlocal exact
        results = [success(copy_cases.query(client, sql)) for client in clients]
        assert results[0] == results[1], (sql, results)
        exact += 1

    def error(sql, code, primary=True):
        nonlocal errors, primary_checks
        results = [failure(copy_cases.query(client, sql)) for client in clients]
        assert results[0][0] == results[1][0] == code, (sql, results)
        if primary:
            assert results[0] == results[1], (sql, results)
            primary_checks += 1
        errors += 1

    def operation(fn):
        nonlocal exact
        results = [success(fn(client)) for client in clients]
        assert results[0] == results[1], results
        exact += 1

    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        query('CREATE TABLE so_owner_a (id int)')
        query('CREATE TABLE so_owner_b (id text)')
        query('CREATE SEQUENCE so_shared START 10')
        error('ALTER SEQUENCE so_missing OWNED BY NONE', '42P01')
        error('ALTER SEQUENCE so_shared OWNED BY so_missing.id', '42P01')
        error('ALTER SEQUENCE so_shared OWNED BY so_owner_a.missing', '42703')
        error('ALTER SEQUENCE so_owner_a OWNED BY so_owner_a.id', '42809')
        error('ALTER SEQUENCE so_shared OWNED BY so_shared.last_value', '42809')
        query('ALTER SEQUENCE so_shared OWNED BY public.so_owner_a.id')
        error('ALTER SEQUENCE so_shared OWNED BY so_owner_b.missing', '42703')
        query('CREATE SEQUENCE so_aaa_owned')
        query('ALTER SEQUENCE so_aaa_owned OWNED BY so_owner_a.id')
        query("ALTER TABLE so_owner_a ALTER id SET DEFAULT nextval('so_shared')")
        query("CREATE TABLE so_external (id int DEFAULT nextval('so_shared'))")
        error('DROP TABLE so_owner_a', '2BP01', primary=False)
        query("SELECT nextval('so_aaa_owned')")
        query('INSERT INTO so_owner_a DEFAULT VALUES')
        query('INSERT INTO so_external DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM so_owner_a')
        query('SELECT COALESCE(id, NULL) FROM so_external')
        query('BEGIN')
        error('DROP TABLE so_owner_a', '2BP01', primary=False)
        error("SELECT nextval('so_shared')", '25P02')
        query('ROLLBACK')
        query("SELECT nextval('so_shared')")

        # Detachment removes ownership, not the independently installed defaults.
        query('ALTER SEQUENCE so_shared OWNED BY NONE')
        error('DROP SEQUENCE so_shared', '2BP01', primary=False)
        query('DROP TABLE so_owner_a')
        error("SELECT nextval('so_aaa_owned')", '42P01')
        query('INSERT INTO so_external DEFAULT VALUES')
        query('SELECT COALESCE(id, NULL) FROM so_external ORDER BY id')
        query('ALTER SEQUENCE so_shared OWNED BY so_owner_b.id')
        error('DROP TABLE so_owner_b', '2BP01', primary=False)
        query('ALTER TABLE so_external ALTER id DROP DEFAULT')
        query('DROP TABLE so_owner_b')
        error("SELECT nextval('so_shared')", '42P01')
        query('DROP TABLE so_external')

        # Owning a sequence does not itself make the table depend on the sequence.
        query('CREATE TABLE so_direct_owner (id int)')
        query('CREATE SEQUENCE so_direct')
        query('ALTER SEQUENCE so_direct OWNED BY so_direct_owner.id')
        query('DROP SEQUENCE so_direct')
        query('INSERT INTO so_direct_owner VALUES (7)')
        query('SELECT COALESCE(id, NULL) FROM so_direct_owner')
        query('CREATE SEQUENCE so_direct')
        query('DROP TABLE so_direct_owner')
        query("SELECT nextval('so_direct')")
        query('DROP SEQUENCE so_direct')

        query('CREATE TABLE so_rollback_owner (id int)')
        query('CREATE SEQUENCE so_rollback START 20')
        query('ALTER SEQUENCE so_rollback OWNED BY so_rollback_owner.id')
        query('BEGIN')
        query('ALTER SEQUENCE so_rollback OWNED BY NONE')
        query("SELECT nextval('so_rollback')")
        query('ROLLBACK')
        query("SELECT currval('so_rollback')")
        query('BEGIN')
        query('DROP TABLE so_rollback_owner')
        query('ROLLBACK')
        query("SELECT nextval('so_rollback')")
        query('DROP TABLE so_rollback_owner')
        error("SELECT nextval('so_rollback')", '42P01')

        # Utility preparation must not apply ownership until execution.
        query('CREATE TABLE so_prepared_owner (id int)')
        query('CREATE SEQUENCE so_prepared')
        operation(lambda client: client.parse('ALTER SEQUENCE so_prepared OWNED BY so_prepared_owner.id', []))
        operation(lambda client: client.bind([]))
        operation(lambda client: client.execute())
        operation(lambda client: client.sync())
        query('DROP TABLE so_prepared_owner')
        error("SELECT nextval('so_prepared')", '42P01')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} sequence-ownership conversations matched exactly; {errors} expected failures matched SQLSTATE, {primary_checks} also matched primary message.')
