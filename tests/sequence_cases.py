"""Sequence definitions and namespace behavior, without sequence value allocation."""
import socket

from extended_protocol_reference import Client
import copy_cases


# PostgreSQL sequence.c init_params normalization, checked independently against
# persisted definitions in storage tests. These are definitions, not nextval state.
DEFINITIONS = [
    ('seq_default', 'CREATE SEQUENCE seq_default',
     {'ty': 'Int8', 'start': 1, 'increment': 1, 'min': 1, 'max': 9223372036854775807, 'cache': 1, 'cycle': False}),
    ('seq_desc', 'CREATE SEQUENCE seq_desc AS smallint INCREMENT BY -3 NO MINVALUE NO MAXVALUE NO CYCLE',
     {'ty': 'Int2', 'start': -1, 'increment': -3, 'min': -32768, 'max': -1, 'cache': 1, 'cycle': False}),
    ('seq_integer', 'CREATE SEQUENCE seq_integer AS integer',
     {'ty': 'Int4', 'start': 1, 'increment': 1, 'min': 1, 'max': 2147483647, 'cache': 1, 'cycle': False}),
    ('seq_explicit', 'CREATE SEQUENCE public.seq_explicit AS bigint MINVALUE -9 MAXVALUE 9 START WITH 3 INCREMENT BY 2 CACHE 1 CYCLE',
     {'ty': 'Int8', 'start': 3, 'increment': 2, 'min': -9, 'max': 9, 'cache': 1, 'cycle': True}),
    ('seq_desc_custom', 'CREATE SEQUENCE seq_desc_custom CACHE 1 CYCLE MAXVALUE 7 MINVALUE -9 INCREMENT -2 AS smallint',
     {'ty': 'Int2', 'start': 7, 'increment': -2, 'min': -9, 'max': 7, 'cache': 1, 'cycle': True}),
    ('seq_full_range', 'CREATE SEQUENCE seq_full_range AS bigint MINVALUE -9223372036854775808 MAXVALUE 9223372036854775807 START 0',
     {'ty': 'Int8', 'start': 0, 'increment': 1, 'min': -9223372036854775808, 'max': 9223372036854775807, 'cache': 1, 'cycle': False}),
    ('Sequence.With.Dot', 'CREATE SEQUENCE public."Sequence.With.Dot" START WITH 5',
     {'ty': 'Int8', 'start': 5, 'increment': 1, 'min': 1, 'max': 9223372036854775807, 'cache': 1, 'cycle': False}),
]


def identifier(name):
    return '"' + name.replace('"', '""') + '"'


QUERIES = []
for name, sql, _ in DEFINITIONS:
    QUERIES.extend([sql, f'DROP SEQUENCE public.{identifier(name)}'])
QUERIES += [
    'CREATE SEQUENCE sequence_reused', 'DROP SEQUENCE sequence_reused',
    'CREATE TABLE sequence_reused (n int)', 'INSERT INTO sequence_reused VALUES (1)',
    'SELECT * FROM sequence_reused', 'DROP TABLE sequence_reused',
]

SCRIPTS = [
    'BEGIN; CREATE SEQUENCE sequence_rolled AS smallint START 5; ROLLBACK;\n'
    'CREATE TABLE sequence_rolled (n int); DROP TABLE sequence_rolled;\n'
    'CREATE SEQUENCE sequence_kept AS integer START 17;\n'
    'BEGIN; DROP SEQUENCE sequence_kept; ROLLBACK;\n'
    'DROP SEQUENCE sequence_kept;\n'
    'BEGIN; CREATE SEQUENCE sequence_committed START 19; COMMIT;\n'
    'DROP SEQUENCE sequence_committed;\n',
    'CREATE SEQUENCE sequence_swap AS smallint START 8;\n'
    'BEGIN; DROP SEQUENCE sequence_swap; CREATE TABLE sequence_swap (n int); ROLLBACK;\n'
    'DROP SEQUENCE sequence_swap;\n'
    'CREATE TABLE sequence_swap (n int); DROP TABLE sequence_swap;\n',
]


def _success(events):
    assert copy_cases.error_code(events) is None, events
    return copy_cases.frames(events)


def _failure(events):
    errors = [event for event in events if event['tag'] == 'E']
    assert len(errors) == 1, events
    fields = errors[0]['fields']
    return fields['C'], fields['M']


def _prepared(client, sql, execute):
    client.events.clear()
    _success(client.parse(sql))
    _success(client.describe('S'))
    _success(client.bind())
    _success(client.describe('P'))
    if execute:
        _success(client.execute())
    _success(client.sync())
    return [(event['tag'], event['body_hex']) for event in client.events if event['direction'] == 'backend']


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = 0
    failures = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        create = 'CREATE SEQUENCE sequence_prepared AS integer MINVALUE 2 MAXVALUE 17 START 5 INCREMENT 3 CYCLE'
        results = [_prepared(client, create, execute=False) for client in clients]
        assert results[0] == results[1], results
        exact += 1
        for sql in ['CREATE TABLE sequence_prepared (n int)', 'DROP TABLE sequence_prepared']:
            results = [_success(copy_cases.query(client, sql)) for client in clients]
            assert results[0] == results[1], results
            exact += 1
        results = [_prepared(client, create, execute=True) for client in clients]
        assert results[0] == results[1], results
        exact += 1
        results = [_prepared(client, 'DROP SEQUENCE sequence_prepared', execute=False) for client in clients]
        assert results[0] == results[1], results
        exact += 1
        results = [_failure(copy_cases.query(client, 'CREATE TABLE sequence_prepared (n int)')) for client in clients]
        assert results[0][0] == '42P07' and results[0] == results[1], results
        failures += 1
        results = [_prepared(client, 'DROP SEQUENCE sequence_prepared', execute=True) for client in clients]
        assert results[0] == results[1], results
        exact += 1

        invalid_options = [
            ('AS text', '22023'), ('INCREMENT 0', '22023'),
            ('AS smallint MINVALUE -32769', '22023'), ('AS smallint MAXVALUE 32768', '22023'),
            ('AS integer MINVALUE -2147483649', '22023'), ('AS integer MAXVALUE 2147483648', '22023'),
            ('MINVALUE 5 MAXVALUE 5', '22023'), ('MINVALUE 10 MAXVALUE 5', '22023'),
            ('MINVALUE 1 MAXVALUE 9 START 0', '22023'), ('MINVALUE 1 MAXVALUE 9 START 10', '22023'),
            ('CACHE 0', '22023'), ('CACHE -1', '22023'),
            ('INCREMENT 1 INCREMENT 1', '42601'), ('MINVALUE 1 NO MINVALUE', '42601'),
            ('MAXVALUE 10 NO MAXVALUE', '42601'), ('START 1 START WITH 2', '42601'),
            ('AS integer AS bigint', '42601'), ('CYCLE NO CYCLE', '42601'), ('CACHE 1 CACHE 1', '42601'),
        ]
        for options, code in invalid_options:
            sql = f'CREATE SEQUENCE sequence_invalid {options}'
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == code and results[0] == results[1], (sql, results)
            failures += 1
            for statement in ['CREATE TABLE sequence_invalid (n int)', 'DROP TABLE sequence_invalid']:
                results = [_success(copy_cases.query(client, statement)) for client in clients]
                assert results[0] == results[1], results
                exact += 1

        for client in clients:
            _success(copy_cases.query(client, 'CREATE TABLE sequence_table (n int)'))
            _success(copy_cases.query(client, 'CREATE SEQUENCE sequence_relation'))
        for sql, code in [
                ('CREATE SEQUENCE sequence_relation INCREMENT 0', '22023'),
                ('CREATE SEQUENCE sequence_table', '42P07'),
                ('DROP SEQUENCE sequence_table', '42809'),
                ('CREATE TABLE sequence_relation (n int)', '42P07'),
                ('DROP TABLE sequence_relation', '42809'),
                ('DROP SEQUENCE sequence_missing', '42P01')]:
            results = [_failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == code and results[0] == results[1], (sql, results)
            failures += 1
        for sql in ['INSERT INTO sequence_table VALUES (1)',
                    'SELECT COALESCE(n, NULL) FROM sequence_table',
                    'DROP TABLE sequence_table', 'DROP SEQUENCE sequence_relation']:
            results = [_success(copy_cases.query(client, sql)) for client in clients]
            assert results[0] == results[1], results
            exact += 1

        errors = []
        for client in clients:
            _success(copy_cases.query(client, 'BEGIN'))
            _success(copy_cases.query(client, 'CREATE SEQUENCE sequence_aborted START 9'))
            errors.append(_failure(copy_cases.query(client, 'CREATE SEQUENCE sequence_aborted')))
            assert copy_cases.error_code(copy_cases.query(client, 'SELECT 1')) == '25P02'
            _success(copy_cases.query(client, 'ROLLBACK'))
        assert errors[0][0] == '42P07' and errors[0] == errors[1], errors
        failures += 1
        for sql in ['CREATE TABLE sequence_aborted (n int)', 'DROP TABLE sequence_aborted']:
            results = [_success(copy_cases.query(client, sql)) for client in clients]
            assert results[0] == results[1], results
            exact += 1

        # Definition storage does not imply cached value allocation support.
        result = copy_cases.query(clients[1], 'CREATE SEQUENCE sequence_cache_gap CACHE 2')
        assert copy_cases.error_code(result) == '0A000', result
        _success(copy_cases.query(clients[1], 'CREATE TABLE sequence_cache_gap (n int)'))
        _success(copy_cases.query(clients[1], 'DROP TABLE sequence_cache_gap'))
    finally:
        for client in clients:
            client.close()
    print(f'{exact} sequence DDL/namespace conversations matched exactly; {failures} definition/namespace failures matched SQLSTATE and primary message. CACHE>1 rejection checked only on Squeal, without parity credit; no sequence value allocation exercised.')
