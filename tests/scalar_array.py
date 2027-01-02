"""Native ANY/SOME/ALL behavior compared with PostgreSQL."""
import json
import struct
import tempfile
from pathlib import Path
from array_cases import binary_array
from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': 0, 'errors': [], 'prepared': 0, 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [Client(pg.port), Client(sq.port)]
        try:
            def compare(sql, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    report['comparisons'] += 1
                else:
                    report['errors'].append({'sql': sql, 'sqlstate': code})

            for scalar in ['1', '2', 'NULL::int', '2::bigint', "'2'", '2::numeric', '2::float8']:
                for array in ["'{}'::int[]", "'{1,2}'::int[]", "'{1,NULL}'::int[]", "'{NULL}'::int[]", 'NULL::int[]', "'{{1,2},{3,4}}'::int[]", "'[0:1]={1,3}'::bigint[]"]:
                    for quantifier in ['ANY', 'SOME', 'ALL']:
                        for operator in ['=', '<>', '<', '<=', '>', '>=']:
                            compare(f'SELECT {scalar} {operator} {quantifier}({array})')
            for sql in [
                "SELECT 'x' = ANY('{x,y}'::text[])",
                "SELECT 'z' <> ALL('{x,y}'::varchar[])",
                "SELECT '10.0.0.1'::inet < ANY('{10.0.0.2,::1}'::inet[])",
                "SELECT 1 = ANY('{1,2}')",
                "SELECT NULL = ANY(NULL)",
                "SELECT NOT 2 = ANY('{1,NULL}'::int[]) AND true",
                'CREATE TABLE items (id int, candidates int[])',
                "INSERT INTO items VALUES (1,'{1,2}'),(2,'{1,NULL}'),(3,'{}'),(4,NULL)",
                'SELECT coalesce(id,NULL) FROM items WHERE id = ANY(candidates) ORDER BY id',
                'SELECT coalesce(id,NULL), id <> ALL(candidates) FROM items ORDER BY id',
            ]:
                compare(sql)
            for sql, code in [('SELECT 1 = ANY(2)', '42809'), ("SELECT true = ANY('{1}'::int[])", '42883')]:
                compare(sql, code)
            for sql, values, formats in [
                ('SELECT $1 = ANY($2)', (b'x', b'{x,y}'), ()),
                ("SELECT $1 = ANY('{1,2}'::int[])", (b'2',), ()),
                ('SELECT 2 = ALL($1)', (b'{2,NULL}',), ()),
                ('SELECT $1::int = ANY($2::int[])', (struct.pack('!i', 2), binary_array(23, [(2, 1)], [struct.pack('!i', 1), struct.pack('!i', 2)])), (1,)),
            ]:
                conversations = []
                for c in clients:
                    events = c.parse(sql)
                    events += c.describe('S')
                    events += c.bind(values, formats=formats)
                    events += c.describe('P')
                    events += c.execute()
                    events += c.sync()
                    assert error_code(events) is None, (sql, events)
                    conversations.append(events)
                assert normalized(conversations[0]) == normalized(conversations[1]), (sql, conversations)
                report['prepared'] += 1
            compare('SELECT 1 = ANY(SELECT 1)')
            assert error_code(query(clients[1], 'SELECT 1 > ANY(SELECT 1)')) == '0A000'
            compare('SELECT 1')
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
