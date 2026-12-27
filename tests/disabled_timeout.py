"""Check statement timeouts, lock precedence and extended cancellation on real servers."""
import importlib.util
import json
import os
import tempfile
import time
from pathlib import Path

from copy_cases import error_code, query
from extended_wire import bind, execute, parse
from wire_server import packet
from extended_protocol_reference import Client
from storage import ROOT, Server


def normalized(events):
    # PostgreSQL source locations are not portable; retain notice/error semantics.
    return [(event['tag'], {key: event['fields'][key] for key in ('C', 'M')})
            if event['tag'] in ('N', 'E') else (event['tag'], event['body_hex'])
            for event in events]


def qualify():
    spec = importlib.util.spec_from_file_location('timeout_reference', ROOT / 'scripts/bench-compare.py')
    reference = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reference)
    env = {key: value for key, value in os.environ.items() if not key.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    report = {'comparisons': [], 'unsupported': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference.Server('postgres', base, env)
        sq = None
        clients = []
        try:
            pg.start()
            sq = Server(base / 'squeal', base)
            clients = [Client(port) for port in (pg.port, sq.port)]

            def compare(sql):
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) is None for result in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)

            for sql in [
                'SHOW statement_timeout', 'SET statement_timeout = 0',
                "SET statement_timeout = '+0'", "SET statement_timeout = '-0'",
                "SET statement_timeout = '000'", "SET statement_timeout = '  +000  '",
                'SHOW STATEMENT_TIMEOUT', 'RESET statement_timeout',
                'SET statement_timeout = DEFAULT', 'RESET ALL',
                'BEGIN', 'SET LOCAL statement_timeout = 0', 'SHOW statement_timeout',
                'COMMIT', 'SHOW statement_timeout',
                'BEGIN', 'SET SESSION statement_timeout = 0', 'ROLLBACK',
                'SHOW statement_timeout', 'SET LOCAL statement_timeout = 0',
                'SHOW statement_timeout', 'SELECT 1',
            ]:
                compare(sql)
            for sql in ['SET statement_timeout = 0', 'SHOW statement_timeout',
                        'RESET statement_timeout', 'SET LOCAL statement_timeout = 0']:
                for phase in [lambda c: c.parse(sql), lambda c: c.describe('S'),
                              lambda c: c.bind(), lambda c: c.describe('P'),
                              lambda c: c.execute(), lambda c: c.sync()]:
                    results = [phase(client) for client in clients]
                    assert all(error_code(result) is None for result in results), (sql, results)
                    assert normalized(results[0]) == normalized(results[1]), (sql, results)
                    report['comparisons'].append('extended: ' + sql)
            for value in ['10000', '0ms', '1h', '2h', '2min', '1001ms']:
                compare(f"SET statement_timeout = '{value}'")
                compare('SHOW statement_timeout')
            for value in ['-1', 'nonsense', '2147483648']:
                sql = f"SET statement_timeout = '{value}'"
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) == '22023' for result in results), results
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)
            for value in ['0.0', '1.5s']:
                sql = f"SET statement_timeout = '{value}'"
                results = [query(client, sql) for client in clients]
                assert error_code(results[1]) == '0A000', (sql, results)
                report['unsupported'].append({'sql': sql, 'postgres': normalized(results[0]),
                                               'squeal': normalized(results[1])})
                compare('RESET statement_timeout')
                compare('SHOW statement_timeout')
            query(clients[1], 'BEGIN')
            assert error_code(query(clients[1], 'SET statement_timeout = -1')) == '22023'
            assert error_code(query(clients[1], 'SHOW statement_timeout')) == '25P02'
            query(clients[1], 'ROLLBACK')
            compare('SHOW statement_timeout')
            report['failed_transaction_recovers'] = True
            compare('SET lock_timeout = 0')
            report['lock_timeout_disabled_supported'] = True
            compare('CREATE TABLE waiting (id int)')
            for statement, lock, code in [(80, 0, '57014'), (80, 500, '57014'), (500, 80, '55P03')]:
                compare(f'SET statement_timeout = {statement}')
                compare(f'SET lock_timeout = {lock}')
                outcomes = []
                for client, port in zip(clients, (pg.port, sq.port), strict=True):
                    holder = Client(port)
                    try:
                        for sql in ('BEGIN', 'LOCK TABLE waiting'):
                            assert error_code(query(holder, sql)) is None
                        start = time.monotonic()
                        result = query(client, 'INSERT INTO waiting VALUES (1)')
                        assert .05 < time.monotonic() - start < 3
                        assert error_code(result) == code, result
                        outcomes.append(normalized(result))
                        assert error_code(query(holder, 'COMMIT')) is None
                    finally:
                        holder.close()
                assert outcomes[0] == outcomes[1], outcomes
                compare('SELECT count(*) FROM waiting')
                report['comparisons'].append(f'lock wait: {statement}/{lock}')
            compare('RESET lock_timeout')
            compare('SET statement_timeout = 100')
            for delay_at in ('parse', 'bind', 'copy'):
                outcomes = []
                for client in clients:
                    if delay_at == 'copy':
                        client.send('Q', b'COPY waiting FROM STDIN\0')
                        assert client.read_until({'G', 'E'})[-1]['tag'] == 'G'
                        time.sleep(.2)
                        client.send('d', b'1\n')
                        client.send('c')
                    else:
                        assert error_code(client.parse('INSERT INTO waiting VALUES (1)')) is None
                        if delay_at == 'bind':
                            assert error_code(client.bind()) is None
                        time.sleep(.2)
                        frames = (bind() if delay_at == 'parse' else b'') + execute()
                        client.sock.sendall(frames + parse('SELECT 123') + packet(b'S'))
                    events = client.read_until({'Z'})
                    assert error_code(events) == '57014', events
                    outcomes.append(normalized(events))
                assert outcomes[0] == outcomes[1], outcomes
                report['comparisons'].append(f'expired: {delay_at}')
                compare('SELECT count(*) FROM waiting')
            compare('RESET statement_timeout')
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
