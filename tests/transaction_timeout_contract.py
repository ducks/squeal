"""Disabled transaction-timeout settings; enabled timers remain explicit gaps."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'unsupported_enabled_values': [], 'syntax_gaps': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            clients = [Client(port) for port in (pg.port, sq.port)]

            def compare(sql, code=None):
                results = [query(client, sql) for client in clients]
                assert all(error_code(result) == code for result in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)

            compare('SHOW transaction_timeout')
            for value in ['0', '+0', '-0', '0ms', '0s', '0min', '0h', '0d', '0x0', '000', '500us', '-500us']:
                compare(f"SET transaction_timeout = '{value}'")
                compare('SHOW transaction_timeout')
            for value in ['-1', '2147483648', 'nonsense']:
                compare(f"SET transaction_timeout = '{value}'", '22023')
                compare('SHOW transaction_timeout')
            for sql in ['RESET transaction_timeout', 'SET transaction_timeout = DEFAULT',
                        'BEGIN', 'SET LOCAL transaction_timeout = 0', 'SHOW transaction_timeout',
                        'COMMIT', 'SHOW transaction_timeout', 'BEGIN',
                        'SET SESSION transaction_timeout = 0', 'ROLLBACK',
                        'SHOW transaction_timeout', 'SET LOCAL transaction_timeout = 0',
                        'RESET ALL', 'SHOW transaction_timeout']:
                compare(sql)
            for sql in ['SET transaction_timeout = 0', 'SHOW transaction_timeout', 'RESET transaction_timeout']:
                for phase in [lambda c: c.parse(sql), lambda c: c.describe('S'),
                              lambda c: c.bind(), lambda c: c.describe('P'),
                              lambda c: c.execute(), lambda c: c.sync()]:
                    results = [phase(client) for client in clients]
                    assert all(error_code(result) is None for result in results), (sql, results)
                    assert normalized(results[0]) == normalized(results[1]), (sql, results)
                    report['comparisons'].append('extended: ' + sql)
            for value in ['1', '1s', '501us', '2147483647']:
                result = query(clients[1], f"SET transaction_timeout = '{value}'")
                assert error_code(result) == '0A000', result
                report['unsupported_enabled_values'].append(value)
                compare('SHOW transaction_timeout')
            for value in ['0.0', '0e3']:
                results = [query(client, f"SET transaction_timeout = '{value}'") for client in clients]
                assert error_code(results[0]) is None and error_code(results[1]) == '0A000'
                report['syntax_gaps'].append({'value': value, 'postgres': normalized(results[0]),
                                               'squeal': normalized(results[1])})
                compare('SHOW transaction_timeout')
            unsupported = clients[1]
            assert error_code(unsupported.parse('SET transaction_timeout = 1000')) is None
            assert error_code(unsupported.bind()) is None
            assert error_code(unsupported.execute()) == '0A000'
            assert unsupported.sync()[-1]['status'] == 'I'
            compare('SHOW transaction_timeout')
            query(unsupported, 'BEGIN')
            assert error_code(query(unsupported, 'SET transaction_timeout = 1000')) == '0A000'
            assert error_code(query(unsupported, 'SELECT 1')) == '25P02'
            query(unsupported, 'ROLLBACK')
            compare('SELECT 1')
            report['unsupported_errors_recover'] = True
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
