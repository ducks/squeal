"""XML mode setting contract and native XML input checks."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'native_xml': [], 'upstream_pass_credit': 0}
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
                if code:
                    assert [[e['fields'].get('H') for e in r if e['tag'] == 'E'] for r in results] == [['Available values: content, document.']] * 2, results
                report['comparisons'].append(sql)

            compare('SHOW xmloption')
            for value in ['content', 'document', 'CONTENT', 'DOCUMENT', 'ConTent']:
                compare(f"SET xmloption = '{value}'")
                compare('SHOW xmloption')
            for value in ['', 'c', 'doc', ' content', 'document ', 'true', '1']:
                compare(f"SET xmloption = '{value}'", '22023')
                compare('SHOW xmloption')
            for sql in ['RESET xmloption', 'BEGIN', 'SET LOCAL xmloption = document',
                        'SHOW xmloption', 'COMMIT', 'SHOW xmloption',
                        'BEGIN', 'SET xmloption = document', 'ROLLBACK', 'SHOW xmloption',
                        "SELECT set_config('xmloption', 'document', false)",
                        'SHOW xmloption', 'RESET ALL', 'SHOW xmloption',
                        'BEGIN', "SET xmloption = 'bad'", 'ROLLBACK',
                        'SHOW xmloption']:
                compare(sql, '22023' if sql.endswith("'bad'") else None)
            for sql in ["SELECT set_config('xmloption', $1, $2)", 'SHOW xmloption']:
                actions = [lambda c: c.parse(sql), lambda c: c.describe('S'),
                           lambda c: c.bind((b'document', b'false') if '$1' in sql else ()),
                           lambda c: c.describe('P'), lambda c: c.execute(), lambda c: c.sync()]
                for action in actions:
                    results = [action(c) for c in clients]
                    assert all(error_code(r) is None for r in results), results
                    assert normalized(results[0]) == normalized(results[1]), results
                    report['comparisons'].append('extended: ' + sql)
            for value in ['content', 'document']:
                compare('SET xmloption = ' + value)
                result = query(clients[1], "SELECT '<a/>'::xml")
                # The pinned PostgreSQL build lacks libxml. Exercise native input separately.
                assert error_code(result) is None, result
                assert [e['value_hex'] for e in result if e['tag'] == 'D'] == [[b'<a/>'.hex()]]
                assert error_code(query(clients[1], "SELECT '<a>'::xml")) == '2200N'
                assert error_code(query(clients[1], "SELECT '<!DOCTYPE a><a/>'::xml")) == '0A000'
                report['native_xml'].append({'value': value, 'events': result})
                compare('SELECT 1')
            for port in (pg.port, sq.port):
                other = Client(port)
                try:
                    result = query(other, 'SHOW xmloption')
                    assert [r['value_hex'] for r in result if r['tag'] == 'D'] == [['636f6e74656e74']], result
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
