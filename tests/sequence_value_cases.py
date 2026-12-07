"""Sequence values through real sessions, including nontransactional effects."""
import socket
import struct

from extended_protocol_reference import Client
import copy_cases


QUERIES = [
    'CREATE SEQUENCE value_ascending AS smallint START 4 INCREMENT 3 MAXVALUE 10 CYCLE',
    "SELECT nextval('value_ascending')", "SELECT nextval('value_ascending') AS value",
    "SELECT nextval('value_ascending')", "SELECT nextval('value_ascending')",
    "SELECT setval('value_ascending', 8, false)", "SELECT nextval('value_ascending')",
    "SELECT setval('value_ascending', 9)", "SELECT nextval('value_ascending')",
    'DROP SEQUENCE value_ascending',
    'CREATE SEQUENCE value_descending AS smallint START -2 INCREMENT -3 MINVALUE -8 CYCLE',
    "SELECT nextval('value_descending')", "SELECT nextval('value_descending')",
    "SELECT nextval('value_descending')", "SELECT nextval('value_descending')",
    'DROP SEQUENCE value_descending',
    'CREATE SEQUENCE value_extreme MINVALUE -9223372036854775808 MAXVALUE 9223372036854775807 START 9223372036854775807 INCREMENT -9223372036854775808 CYCLE',
    "SELECT nextval('value_extreme')", "SELECT nextval('value_extreme')",
    "SELECT nextval('value_extreme')", 'DROP SEQUENCE value_extreme',
    'SELECT nextval(NULL)', 'SELECT currval(NULL)', 'SELECT setval(NULL, 1)',
    'CREATE SEQUENCE value_null', "SELECT setval('value_null', NULL)",
    "SELECT setval('value_null', 8, NULL)", "SELECT nextval('value_null')",
    'DROP SEQUENCE value_null',
]

SCRIPTS = [
    'CREATE SEQUENCE value_session START 7;\n'
    "SELECT nextval('value_session'); SELECT currval('value_session'); SELECT lastval();\n"
    "SELECT setval('value_session', 20, false); SELECT currval('value_session'); SELECT lastval();\n"
    "SELECT nextval('value_session'); SELECT setval('value_session', 30, true);\n"
    "SELECT currval('value_session'); SELECT lastval();\n"
    "BEGIN; SELECT nextval('value_session'); ROLLBACK; SELECT currval('value_session');\n"
    "SELECT nextval('value_session'); DROP SEQUENCE value_session;\n",
    'BEGIN; CREATE SEQUENCE value_new START 11;\n'
    "SELECT nextval('value_new'); SELECT nextval('value_new'); COMMIT;\n"
    "SELECT nextval('value_new'); DROP SEQUENCE value_new;\n"
    'BEGIN; CREATE SEQUENCE value_new START 11;\n'
    "SELECT nextval('value_new'); ROLLBACK; CREATE SEQUENCE value_new START 11;\n"
    "SELECT nextval('value_new'); DROP SEQUENCE value_new;\n",
]


def success(events):
    assert copy_cases.error_code(events) is None, events
    return copy_cases.frames(events)


def failure(events):
    errors = [event for event in events if event['tag'] == 'E']
    assert len(errors) == 1, events
    return errors[0]['fields']['C'], errors[0]['fields']['M']


def named_parse(client, name, sql):
    client.send('P', name.encode() + b'\0' + sql.encode() + b'\0\0\0')
    client.send('H')
    return client.read_until({'1', 'E'})


def named_bind(client, name, binary=False):
    client.send('B', b'\0' + name.encode() + b'\0\0\0\0\0' + struct.pack('!HH', 1, int(binary)))
    client.send('H')
    return client.read_until({'2', 'E'})


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = 0
    errors = 0

    def query(sql):
        nonlocal exact
        results = [success(copy_cases.query(client, sql)) for client in clients]
        assert results[0] == results[1], (sql, results)
        exact += 1

    def error(sql, code):
        nonlocal errors
        results = [failure(copy_cases.query(client, sql)) for client in clients]
        assert results[0][0] == code and results[0] == results[1], (sql, results)
        errors += 1

    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        error('SELECT lastval()', '55000')
        query('CREATE SEQUENCE value_set_only')
        query("SELECT setval('value_set_only', 44, true)")
        query("SELECT currval('value_set_only')")
        error('SELECT lastval()', '55000')
        query('DROP SEQUENCE value_set_only')
        query('CREATE SEQUENCE value_protocol MINVALUE -2 MAXVALUE 3 START 1')
        error("SELECT currval('value_protocol')", '55000')
        query("SELECT setval('value_protocol', 2, false)")
        error("SELECT currval('value_protocol')", '55000')
        error('SELECT lastval()', '55000')
        query("SELECT nextval('value_protocol')")
        query("SELECT currval('value_protocol')")
        query('SELECT lastval()')
        query('BEGIN')
        query("SELECT nextval('value_protocol')")
        error("SELECT nextval('value_protocol')", '2200H')
        error("SELECT currval('value_protocol')", '25P02')
        query('ROLLBACK')
        query("SELECT currval('value_protocol')")
        query("SELECT setval('value_protocol', -2)")
        query("SELECT nextval('value_protocol')")
        error("SELECT setval('value_protocol', -3)", '22003')
        error("SELECT setval('value_protocol', 4, false)", '22003')
        query("SELECT currval('value_protocol')")
        query('BEGIN')
        query("SELECT setval('value_protocol', 2)")
        query('ROLLBACK')
        query("SELECT nextval('value_protocol')")

        # A different session sees shared state but has no inherited currval.
        others = [Client(reference_port), Client(squeal_port)]
        try:
            results = [failure(copy_cases.query(client, "SELECT currval('value_protocol')")) for client in others]
            assert results[0][0] == '55000' and results[0] == results[1], results
            errors += 1
            results = [success(copy_cases.query(client, "SELECT setval('value_protocol', 0)")) for client in others]
            assert results[0] == results[1], results
            exact += 1
        finally:
            for client in others:
                client.close()
        query("SELECT currval('value_protocol')")
        query("SELECT nextval('value_protocol')")

        query('CREATE SEQUENCE value_prepared START 41')
        for operation in [lambda client: named_parse(client, 'allocate', "SELECT nextval('value_prepared') AS value"),
                          lambda client: named_bind(client, 'allocate'), lambda client: client.describe('P'),
                          lambda client: client.sync()]:
            results = [success(operation(client)) for client in clients]
            assert results[0] == results[1], results
            exact += 1
        error("SELECT currval('value_prepared')", '55000')
        # Rebind both result formats. Parse and the unused first Bind did not allocate.
        for binary in [False, True]:
            for operation in [lambda client: named_bind(client, 'allocate', binary),
                              lambda client: client.describe('P'), lambda client: client.execute(),
                              lambda client: client.sync()]:
                results = [success(operation(client)) for client in clients]
                assert results[0] == results[1], results
                exact += 1
        query("SELECT currval('value_prepared')")
        query('DROP SEQUENCE value_prepared')
        query('CREATE SEQUENCE value_prepared START 90')
        error("SELECT currval('value_prepared')", '55000')
        # PostgreSQL replans on DDL invalidation. A bounded Squeal rejection is
        # recorded separately below, never counted as differential success.
        stale = []
        for client in clients:
            events = named_bind(client, 'allocate')
            if copy_cases.error_code(events) is None:
                events = client.execute()
            stale.append(events)
            client.sync()
        success(stale[0])
        assert [event.get('value_hex') for event in stale[0] if event['tag'] == 'D'] == [[b'90'.hex()]], stale
        assert copy_cases.error_code(stale[1]) == '0A000', stale[1]
        # Align the reference after its successful replan consumed 90.
        success(copy_cases.query(clients[0], "SELECT setval('value_prepared', 90, false)"))
        query("SELECT nextval('value_prepared')")
        query('DROP SEQUENCE value_prepared')
        query('DROP SEQUENCE value_protocol')

        query('CREATE SEQUENCE value_negative START -1 INCREMENT -9223372036854775808')
        query("SELECT nextval('value_negative')")
        error("SELECT nextval('value_negative')", '2200H')
        query('DROP SEQUENCE value_negative')
        query('CREATE SEQUENCE value_positive START 1 INCREMENT 9223372036854775807')
        query("SELECT nextval('value_positive')")
        error("SELECT nextval('value_positive')", '2200H')
        query('DROP SEQUENCE value_positive')

        query('CREATE SEQUENCE "Mixed.Seq" START 12')
        query("SELECT pg_catalog.nextval('public.\"Mixed.Seq\"')")
        query('BEGIN')
        query('DROP SEQUENCE "Mixed.Seq"')
        error('SELECT lastval()', '55000')
        query('ROLLBACK')
        query("SELECT currval('public.\"Mixed.Seq\"')")
        query('SELECT lastval()')
        query('DROP SEQUENCE "Mixed.Seq"')
        error('SELECT lastval()', '55000')
        query('BEGIN')
        query('CREATE SEQUENCE value_rolled_back')
        query("SELECT nextval('value_rolled_back')")
        query('ROLLBACK')
        error('SELECT lastval()', '55000')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} sequence-value conversations matched exactly; {errors} failures matched SQLSTATE and primary message; stale prepared-plan rejection checked separately as a Squeal limitation, without parity credit.')
