"""Row-security setting contract; policies remain unsupported."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'unsupported_policies': [], 'upstream_pass_credit': 0}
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

            compare('SHOW row_security')
            for value in ['true', 't', 'tr', 'tru', 'yes', 'y', 'ye', 'on', '1',
                          'false', 'f', 'fa', 'fal', 'fals', 'no', 'n', 'of', 'off', '0', 'TRUE', 'OFF']:
                compare(f"SET row_security = '{value}'")
                compare('SHOW row_security')
            for value in ['', 'o', '2', '+1', ' true', 'false ', 'enabled', 'trueish']:
                compare(f"SET row_security = '{value}'", '22023')
                compare('SHOW row_security')
            for sql in ['RESET row_security', 'BEGIN', 'SET LOCAL row_security = off',
                        'SHOW row_security', 'COMMIT', 'SHOW row_security',
                        'BEGIN', 'SET row_security = off', 'ROLLBACK', 'SHOW row_security',
                        "SELECT set_config('row_security', 'false', false)",
                        'SHOW row_security', 'RESET ALL', 'SHOW row_security',
                        'BEGIN', "SET row_security = 'bad'", 'ROLLBACK',
                        'SHOW row_security']:
                compare(sql, '22023' if sql.endswith("'bad'") else None)
            for sql in ["SELECT set_config('row_security', $1, $2)", 'SHOW row_security']:
                actions = [lambda c: c.parse(sql), lambda c: c.describe('S'),
                           lambda c: c.bind((b'off', b'false') if '$1' in sql else ()),
                           lambda c: c.describe('P'), lambda c: c.execute(), lambda c: c.sync()]
                for action in actions:
                    results = [action(c) for c in clients]
                    assert all(error_code(r) is None for r in results), results
                    assert normalized(results[0]) == normalized(results[1]), results
                    report['comparisons'].append('extended: ' + sql)
            compare('CREATE TABLE plain_rows (id integer)')
            compare('INSERT INTO plain_rows VALUES (7)')
            for value in ['on', 'off']:
                compare('SET row_security = ' + value)
                for sql in ['CREATE POLICY rejected_policy ON plain_rows USING (true)',
                            'ALTER TABLE plain_rows ENABLE ROW LEVEL SECURITY',
                            'ALTER TABLE plain_rows FORCE ROW LEVEL SECURITY']:
                    result = query(clients[1], sql)
                    assert error_code(result) in ('0A000', '42601'), result
                    report['unsupported_policies'].append({'value': value, 'sql': sql, 'events': result})
                    compare('SELECT COALESCE(id, NULL) AS id FROM plain_rows')
            for port in (pg.port, sq.port):
                other = Client(port)
                try:
                    result = query(other, 'SHOW row_security')
                    assert [r['value_hex'] for r in result if r['tag'] == 'D'] == [['6f6e']], result
                finally:
                    other.close()
            report['independent_defaults'] = True
            # PostgreSQL-only policy semantics, never counted as Squeal passes.
            ref = clients[0]
            for sql in ['CREATE ROLE policy_reader', 'GRANT SELECT ON plain_rows TO policy_reader',
                        'ALTER TABLE plain_rows ENABLE ROW LEVEL SECURITY',
                        'CREATE POLICY only_other_rows ON plain_rows USING (id = 9)',
                        'SET ROLE policy_reader', 'SET row_security = on']:
                result = query(ref, sql)
                assert error_code(result) is None, (sql, result)
            filtered = query(ref, 'SELECT id FROM plain_rows')
            assert error_code(filtered) is None and not any(e['tag'] == 'D' for e in filtered), filtered
            assert error_code(query(ref, 'SET row_security = off')) is None
            denied = query(ref, 'SELECT id FROM plain_rows')
            assert error_code(denied) == '42501', denied
            report['reference_only_policy'] = {'on': filtered, 'off': denied, 'squeal_pass_credit': 0}
        finally:
            for c in clients:
                c.close()
            if sq is not None:
                sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
