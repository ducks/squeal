"""Real PostgreSQL differential qualification of bounded set_config calls."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'extended_comparisons': 0, 'unsupported': [], 'error_checks': []}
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
                assert all(error_code(r) == code for r in results), (sql, results)
                if code is None:
                    assert normalized(results[0]) == normalized(results[1]), (sql, results)
                    report['comparisons'].append(sql)
                else:
                    fields = [next(e['fields'] for e in r if e['tag'] == 'E') for r in results]
                    assert [(f['C'], f['M']) for f in fields] == [(fields[0]['C'], fields[0]['M'])] * 2
                    assert results[0][-1]['status'] == results[1][-1]['status']
                    report['error_checks'].append({'sql': sql, 'postgres': normalized(results[0]),
                                                  'squeal': normalized(results[1]),
                                                  'frames_match': normalized(results[0]) == normalized(results[1])})
                return results

            for sql in [
                "SELECT pg_catalog.set_config('client_encoding', 'UNICODE', false)",
                'SHOW client_encoding',
                "SELECT set_config('CLIENT_ENCODING', 'utf-8', false) AS configured",
                "SELECT set_config('client_encoding', NULL, false)",
                "SELECT set_config('lock_timeout', '100ms', false)",
                'SHOW lock_timeout',
                "SELECT set_config('lock_timeout', NULL, NULL)",
                "SELECT set_config('TimeZone', 'America/Los_Angeles', NULL)",
                'SHOW TimeZone',
                "SELECT set_config('TimeZone', NULL, false)",
                "SELECT set_config('search_path', 'public', false)",
                'SHOW search_path',
                "SELECT set_config('search_path', 'another_schema', false)",
                'SHOW search_path',
                "SELECT set_config('search_path', NULL, false)",
                "SELECT set_config('lc_numeric', 'POSIX', false)",
                'SHOW lc_numeric',
                "SELECT set_config('lc_numeric', NULL, false)",
                'SHOW lc_numeric',
                "SELECT set_config('client_encoding', 'UNICODE', true)",
                'SHOW client_encoding',
                'BEGIN',
                "SELECT set_config('client_encoding', 'UNICODE', false)",
                "SELECT set_config('client_encoding', 'UTF8', true)",
                'SHOW client_encoding', 'COMMIT', 'SHOW client_encoding',
                'BEGIN', "SELECT set_config('client_encoding', 'UTF8', false)",
                'ROLLBACK', 'SHOW client_encoding', 'RESET client_encoding',
                'BEGIN', "SELECT set_config('lock_timeout', '3s', true)",
                'SHOW lock_timeout', 'COMMIT', 'SHOW lock_timeout',
                'BEGIN', "SELECT set_config('lock_timeout', '3s', false)",
                "SELECT set_config('lock_timeout', NULL, true)",
                'COMMIT', 'SHOW lock_timeout', 'RESET lock_timeout',
                'SHOW lock_timeout', 'RESET lock_timeout',
            ]:
                compare(sql)
            compare("SELECT set_config($2, 'x', false)", '42P02')
            compare("SELECT set_config(NULL, 'x', false)", '22004')
            compare("SELECT set_config('no_such_setting', 'x', false)", '42704')
            compare('BEGIN')
            compare("SELECT set_config('client_encoding', 'UNICODE', false)")
            compare("SELECT set_config(NULL, NULL, NULL)", '22004')
            compare('SELECT 1', '25P02')
            compare('ROLLBACK')
            compare('SHOW client_encoding')

            def phase(operation):
                results = [operation(client) for client in clients]
                assert all(error_code(r) is None for r in results), results
                assert normalized(results[0]) == normalized(results[1]), results
                report['extended_comparisons'] += 1
                return results

            # Inference, metadata and parameter values; local scope survives Execute
            # and expires at Sync, including a subsequent SHOW in the same transaction.
            phase(lambda c: c.parse('SELECT set_config($1, $2, $3) AS result'))
            phase(lambda c: c.describe('S'))
            phase(lambda c: c.bind([b'client_encoding', b'UNICODE', b't'], [0], [0]))
            phase(lambda c: c.describe('P'))
            phase(lambda c: c.execute())
            phase(lambda c: c.parse('SHOW client_encoding'))
            phase(lambda c: c.bind())
            phase(lambda c: c.execute())
            phase(lambda c: c.sync())
            compare('SHOW client_encoding')
            # Parse and Bind must not assign even for a literal call.
            phase(lambda c: c.parse("SELECT set_config('client_encoding', 'UNICODE', false)"))
            phase(lambda c: c.bind())
            phase(lambda c: c.sync())
            compare('SHOW client_encoding')
            # Reuse the statement with changing parameters and binary boolean input.
            phase(lambda c: c.parse('SELECT set_config($1, $2, $3)', [25, 25, 16]))
            for values in [[b'lock_timeout', b'12ms', b'\0'], [b'lock_timeout', None, None]]:
                phase(lambda c, v=values: c.bind(v, [0, 0, 1], [1]))
                phase(lambda c: c.describe('P'))
                phase(lambda c: c.execute())
                phase(lambda c: c.sync())
            compare('SHOW lock_timeout')
            # A later Execute error rolls back the same implicit transaction.
            phase(lambda c: c.parse("SELECT set_config('client_encoding', 'UNICODE', false)"))
            phase(lambda c: c.bind())
            phase(lambda c: c.execute())
            phase(lambda c: c.parse("SELECT set_config(NULL, NULL, false)"))
            phase(lambda c: c.bind())
            errors = [c.execute() for c in clients]
            assert all(error_code(r) == '22004' for r in errors), errors
            assert normalized(errors[0]) == normalized(errors[1]), errors
            phase(lambda c: c.sync())
            compare('SHOW client_encoding')
            for port in [pg.port, sq.port]:
                other = Client(port)
                try:
                    assert error_code(query(other, "SELECT set_config('client_encoding', 'UNICODE', false)")) is None
                finally:
                    other.close()
            compare('SHOW client_encoding')
            report['independent_sessions'] = True
            compare("SELECT set_config('lock_timeout', '7s', false); SELECT 1")
            compare("SHOW lock_timeout")
            compare("RESET lock_timeout")
            for sql in [
                "SELECT set_config('search_path', 'one,two,three', false)",
                "SELECT set_config('client_encoding', 'LATIN2', false)",
                "SELECT set_config('lock_timeout', '0', false) WHERE false",
                "SELECT set_config('lock_timeout', '0', false), 1",
                "SELECT set_config('lock_timeout', '0'::text, false)",
            ]:
                result = query(clients[1], sql)
                assert error_code(result) in ['0A000', '42883'], (sql, result)
                report['unsupported'].append({'sql': sql, 'sqlstate': error_code(result)})
            compare('SHOW search_path')
            compare('SHOW client_encoding')
            compare('SHOW lock_timeout')
        finally:
            for client in clients:
                client.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
