"""ARRAY constructors compared with pinned PostgreSQL, including wire metadata."""
import json
import tempfile
from pathlib import Path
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

            constructors = [
                'ARRAY[1,2,3]', 'ARRAY[1,NULL,3]', 'ARRAY[NULL,NULL]', "ARRAY['a','b']",
                'ARRAY[1,2::bigint]', 'ARRAY[NULL,2::bigint]', 'ARRAY[]::int[]',
                'ARRAY[]::varchar(2)[]', "ARRAY['long','x']::varchar(2)[]",
                "ARRAY['x'::varchar(2),'y'::varchar(2)]", "ARRAY['x'::varchar(2),'y'::varchar(3)]",
                "ARRAY['10.0.0.1'::inet,'::1'::inet]", "ARRAY['10.0.0.1','::1']::inet[]",
                'ARRAY[[1,2],[3,4]]', 'ARRAY[ARRAY[1,2],ARRAY[3,4]]',
                'ARRAY[ARRAY[1,2],ARRAY[3::bigint,4]]',
                'ARRAY[ARRAY[],ARRAY[]]::int[]', 'ARRAY[NULL::int[],NULL::int[]]',
                "ARRAY['{}'::int[],NULL::int[]]", "ARRAY['[0:1]={1,2}'::int[],'[0:1]={3,4}'::int[]]",
                "ARRAY[['1','2'],['3','4']]::int[]", "ARRAY[1,'2',NULL]",
                "ARRAY[1,2]::text[]", 'ARRAY[NULL]::varchar(2)[]',
            ]
            for expression in constructors:
                compare('SELECT ' + expression)
            for sql, code in [
                ('SELECT ARRAY[]', '42P18'),
                ('SELECT ARRAY[ARRAY[],ARRAY[]]', '42P18'),
                ('SELECT ARRAY[[1],[2,3]]', '2202E'),
                ('SELECT ARRAY[ARRAY[1],NULL::int[]]', '2202E'),
                ("SELECT ARRAY['{}'::int[],ARRAY[1]]", '2202E'),
                ("SELECT ARRAY['[0:1]={1,2}'::int[],'{3,4}'::int[]]", '2202E'),
                ('SELECT ARRAY[1,true]', '42804'),
                ('SELECT ARRAY[ARRAY[1],2]', '42804'),
                ("SELECT ARRAY['bad',1]", '22P02'),
                ('SELECT ARRAY[[[[[[[1]]]]]]]', '54000'),
            ]:
                compare(sql, code)
            for sql in ['CREATE TABLE inputs (id int, label text)', "INSERT INTO inputs VALUES(1,'one'),(2,NULL)",
                        'SELECT ARRAY[id,3],ARRAY[label,NULL] FROM inputs ORDER BY id',
                        'SELECT coalesce(id,NULL) FROM inputs WHERE id=ANY(ARRAY[1,3]) ORDER BY id',
                        'SELECT 1=ANY(ARRAY[NULL,1]), 2=ALL(ARRAY[2,2])',
                        'SELECT ARRAY[ARRAY[1,2],ARRAY[3,4]]::bigint[]',
                        'SELECT ARRAY[[[[[[1]]]]]]',
                        'CREATE TABLE stored_arrays (items int[])',
                        'INSERT INTO stored_arrays VALUES (ARRAY[1,NULL,3]),(ARRAY[]::int[])',
                        'SELECT coalesce(items,NULL) FROM stored_arrays ORDER BY items']:
                compare(sql)
            for sql, values in [('SELECT ARRAY[$1,2]', (b'1',)), ('SELECT ARRAY[$1]', (b'text',)),
                                ('SELECT ARRAY[ARRAY[$1],ARRAY[$2]]::int[]', (b'1',b'2')),
                                ('SELECT ARRAY[$1::int[],$2::int[]]', (b'{1,2}',b'{3,4}'))]:
                for results in [(), (1,)]:
                    conversations = []
                    for c in clients:
                        events = c.parse(sql)
                        events += c.describe('S')
                        events += c.bind(values, results=results)
                        events += c.describe('P')
                        events += c.execute()
                        events += c.sync()
                        assert error_code(events) is None, (sql, events)
                        conversations.append(events)
                    assert normalized(conversations[0]) == normalized(conversations[1]), (sql, conversations)
                    report['prepared'] += 1
            for sql in ['SELECT ARRAY[true,false]', 'SELECT ARRAY(SELECT 1)']:
                assert error_code(query(clients[1], sql)) == '0A000'
            for sql, values in [
                ('SELECT ARRAY[$1::int[],$2::int[]]', (('{' + ','.join(['1'] * 6000) + '}').encode(),) * 2),
                ('SELECT ARRAY[' + ','.join(['$1'] * 80) + ']', (b'x' * (512 * 1024),)),
            ]:
                c = clients[1]
                assert error_code(c.parse(sql)) is None
                assert error_code(c.bind(values)) is None
                assert error_code(c.execute()) == '0A000'
                c.sync()
            report['native_capacity_checks'] = 2
            deep = '1'
            for _ in range(40):
                deep = 'ARRAY[[' + deep + ']]'
            assert error_code(query(clients[1], 'SELECT ' + deep + '::int[]')) == '54000'
            report['mixed_syntax_depth_checks'] = 1
            compare('SELECT 1')
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
