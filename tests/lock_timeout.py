"""Real PostgreSQL/Squeal setting and lock-contention comparisons."""
import concurrent.futures
import importlib.util
import json
import os
import tempfile
import threading
import time
from pathlib import Path

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server


def qualify():
    spec = importlib.util.spec_from_file_location('lock_reference', ROOT / 'scripts/bench-compare.py')
    reference = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reference)
    env = {key: value for key, value in os.environ.items() if not key.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    report = {'comparisons': [], 'unsupported': [], 'contention': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference.Server('postgres', base, env)
        sq = None
        clients = []
        try:
            pg.start()
            sq = Server(base / 'squeal', base)
            clients = [Client(port) for port in (pg.port, sq.port)]

            def compare(sql, expected_error=None):
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) == expected_error for result in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)

            compare('SHOW lock_timeout')
            for value in ['0', '+0', '-0', '010', '0x10', '0Xf', '100', '1000',
                          '60s', '60min', '24h', '1d', '500us', '1500us', '2500us',
                          '-500us', '2147483647', '  +100 ms  ']:
                compare(f"SET lock_timeout = '{value}'")
                compare('SHOW lock_timeout')
            for value in ['-1', '2147483648', '1MS', '1 s junk', '', '09']:
                compare(f"SET lock_timeout = '{value}'", '22023')
                compare('SHOW lock_timeout')
            for sql in ['RESET lock_timeout', 'SET lock_timeout = 50', 'BEGIN',
                        'SET LOCAL lock_timeout = 10', 'SHOW lock_timeout', 'COMMIT',
                        'SHOW lock_timeout', 'BEGIN', 'SET lock_timeout = 20',
                        'ROLLBACK', 'SHOW lock_timeout', 'SET LOCAL lock_timeout = 0',
                        'SHOW lock_timeout', 'SET lock_timeout = DEFAULT', 'SHOW lock_timeout',
                        'RESET ALL', 'SHOW lock_timeout']:
                compare(sql)
            for sql in ['SET lock_timeout = 100', 'SHOW lock_timeout', 'RESET lock_timeout']:
                for phase in [lambda c: c.parse(sql), lambda c: c.describe('S'),
                              lambda c: c.bind(), lambda c: c.describe('P'),
                              lambda c: c.execute(), lambda c: c.sync()]:
                    results = [phase(client) for client in clients]
                    assert all(error_code(result) is None for result in results), (sql, results)
                    assert normalized(results[0]) == normalized(results[1]), (sql, results)
                    report['comparisons'].append('extended: ' + sql)
            for value in ['0.0', '1e3', '.5s']:
                results = [query(client, f"SET lock_timeout = '{value}'") for client in clients]
                assert error_code(results[1]) == '0A000'
                report['unsupported'].append({'value': value, 'postgres': normalized(results[0]),
                                               'squeal': normalized(results[1])})
                compare('RESET lock_timeout')
            # Identical uncommitted DROP holds the table lock in PG and catalog lock in Squeal.
            compare('CREATE TABLE timeout_rows (id int)')
            for engine, waiter, port in zip(['postgres', 'squeal'], clients, [pg.port, sq.port]):
                owner = Client(port)
                try:
                    def ok(client, sql):
                        result = query(client, sql)
                        assert error_code(result) is None, (engine, sql, result)
                        return result
                    ok(waiter, 'SET lock_timeout = 50')
                    ok(owner, 'BEGIN')
                    ok(owner, 'DROP TABLE timeout_rows')
                    started = time.monotonic()
                    result = query(waiter, 'INSERT INTO timeout_rows VALUES (1)')
                    elapsed = time.monotonic() - started
                    assert error_code(result) == '55P03', result
                    assert next(e for e in result if e['tag'] == 'E')['fields']['M'] == 'canceling statement due to lock timeout'
                    assert result[-1]['status'] == 'I'
                    assert elapsed >= .02
                    parse_started = time.monotonic()
                    parsed = waiter.parse('SELECT * FROM timeout_rows')
                    parse_elapsed = time.monotonic() - parse_started
                    assert parse_elapsed >= .02
                    assert error_code(parsed) == '55P03', parsed
                    assert waiter.sync()[-1]['status'] == 'I'
                    ok(owner, 'ROLLBACK')
                    rows = ok(waiter, 'SELECT * FROM timeout_rows')
                    assert not [event for event in rows if event['tag'] == 'D']
                    ok(waiter, 'INSERT INTO timeout_rows VALUES (2)')
                    ok(waiter, 'SET lock_timeout = 0')
                    ok(owner, 'BEGIN')
                    ok(owner, 'DROP TABLE timeout_rows')
                    sent = threading.Event()
                    def blocked_read():
                        waiter.send('Q', b'SELECT * FROM timeout_rows\0')
                        sent.set()
                        return waiter.read_until({'Z'})
                    with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
                        future = pool.submit(blocked_read)
                        assert sent.wait(2)
                        try:
                            early = future.result(timeout=.1)
                        except concurrent.futures.TimeoutError:
                            early = None
                        finally:
                            ok(owner, 'ROLLBACK')
                        assert early is None, early
                        result = future.result(timeout=5)
                        assert error_code(result) is None, result
                        assert [e['value_hex'] for e in result if e['tag'] == 'D'] == [['32']]
                    report['contention'].append({'engine': engine, 'timeout_seconds': elapsed,
                                                 'parse_timeout_seconds': parse_elapsed,
                                                 'no_timed_out_write': True, 'extended_recovery': True,
                                                 'disabled_wait_released': True})
                finally:
                    owner.close()
            compare('DROP TABLE timeout_rows')
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
