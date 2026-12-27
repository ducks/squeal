"""Routine validation setting contract for supported and unsupported bodies."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'unsupported_routines': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            clients = [Client(p) for p in (pg.port, sq.port)]

            def compare(sql, code=None):
                results = [query(c, sql) for c in clients]
                assert all(error_code(r) == code for r in results), (sql, results)
                assert normalized(results[0]) == normalized(results[1]), (sql, results)
                report['comparisons'].append(sql)

            compare('SHOW check_function_bodies')
            for value in ['true', 't', 'tr', 'tru', 'yes', 'y', 'ye', 'on', '1',
                          'false', 'f', 'fa', 'fal', 'fals', 'no', 'n', 'of', 'off', '0', 'TRUE', 'OFF']:
                compare(f"SET check_function_bodies = '{value}'")
                compare('SHOW check_function_bodies')
            for value in ['', 'o', '2', '+1', ' true', 'false ', 'enabled', 'trueish']:
                compare(f"SET check_function_bodies = '{value}'", '22023')
                compare('SHOW check_function_bodies')
            for sql in ['RESET check_function_bodies', 'BEGIN', 'SET LOCAL check_function_bodies = off',
                        'SHOW check_function_bodies', 'COMMIT', 'SHOW check_function_bodies',
                        'BEGIN', 'SET check_function_bodies = off', 'ROLLBACK', 'SHOW check_function_bodies',
                        "SELECT set_config('check_function_bodies', 'false', false)",
                        'SHOW check_function_bodies', 'RESET ALL', 'SHOW check_function_bodies',
                        'BEGIN', "SET check_function_bodies = 'bad'", 'ROLLBACK',
                        'SHOW check_function_bodies']:
                compare(sql, '22023' if sql.endswith("'bad'") else None)
            for sql in ["SELECT set_config('check_function_bodies', $1, $2)", 'SHOW check_function_bodies']:
                actions = [lambda c: c.parse(sql), lambda c: c.describe('S'),
                           lambda c: c.bind((b'off', b'false') if '$1' in sql else ()),
                           lambda c: c.describe('P'), lambda c: c.execute(), lambda c: c.sync()]
                for action in actions:
                    results = [action(c) for c in clients]
                    assert all(error_code(r) is None for r in results), results
                    assert normalized(results[0]) == normalized(results[1]), results
                    report['comparisons'].append('extended: ' + sql)
            for value in ['on', 'off']:
                compare('SET check_function_bodies = ' + value)
                compare("CREATE FUNCTION constant_body() RETURNS integer LANGUAGE SQL AS 'SELECT 1'")
                compare("SELECT constant_body()")
                compare("DROP FUNCTION constant_body()")
                result = query(clients[1], "CREATE FUNCTION unsupported_body() RETURNS integer LANGUAGE SQL AS 'SELECT 1 FROM pg_proc'")
                assert error_code(result) in ('0A000', '42601'), result
                report['unsupported_routines'].append({'value': value, 'events': result})
                compare('SELECT 1')
            for port in (pg.port, sq.port):
                other = Client(port)
                try:
                    result = query(other, 'SHOW check_function_bodies')
                    assert [r['value_hex'] for r in result if r['tag'] == 'D'] == [['6f6e']], result
                finally:
                    other.close()
            report['independent_defaults'] = True
        finally:
            for c in clients:
                c.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
