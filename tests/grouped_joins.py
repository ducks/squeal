"""Grouped join trees and implicit aliases against pinned PostgreSQL."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': 0, 'errors': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def compare(sql, expected=None, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    if expected is not None:
                        assert rows(events[0]) == expected, (sql, events)
                    report['comparisons'] += 1
                else:
                    report['errors'].append({'sql': sql, 'sqlstate': code})

            for name in ['a', 'b', 'c']:
                compare(f'CREATE TABLE {name} (id int)')
            compare('INSERT INTO a VALUES (1),(2),(NULL)')
            compare('INSERT INTO b VALUES (1),(3)')
            compare('INSERT INTO c VALUES (3)')
            for source in ['a x', 'a AS x', 'public.a x', 'a "x"', 'a integer']:
                alias = 'integer' if source.endswith('integer') else 'x'
                compare(f'SELECT coalesce({alias}.id,NULL) FROM {source} WHERE {alias}.id IS NOT NULL ORDER BY {alias}.id LIMIT 1', [['1']])
            compare('SELECT coalesce("where".id,NULL) FROM a "where" WHERE "where".id=1', [['1']])
            for source, expected in [
                ('(a x LEFT JOIN b y ON x.id=y.id) JOIN c z ON y.id=z.id', []),
                ('a x LEFT JOIN (b y JOIN c z ON y.id=z.id) ON x.id=y.id', [['1', None, None], ['2', None, None], [None, None, None]]),
                ('((a x LEFT JOIN b y ON x.id=y.id) LEFT JOIN c z ON y.id=z.id)', [['1', '1', None], ['2', None, None], [None, None, None]]),
            ]:
                compare(f'SELECT coalesce(x.id,NULL),coalesce(y.id,NULL),coalesce(z.id,NULL) FROM {source} ORDER BY x.id', expected)
            compare('SELECT coalesce(x.id,NULL),coalesce(y.id,NULL) FROM (((a x JOIN b y ON x.id=y.id)))', [['1', '1']])
            for sql, code in [
                ('SELECT a.id FROM a x', '42P01'),
                ('SELECT x.id FROM a x JOIN b x ON true', '42712'),
                ('SELECT * FROM (a)', '42601'),
                ('SELECT * FROM (a x JOIN b y ON x.id=y.id', '42601'),
                ('SELECT * FROM (a x JOIN b y ON missing=y.id)', '42703'),
                ('SELECT * FROM a x, (b y JOIN c z ON x.id=z.id)', '42P01'),
            ]:
                compare(sql, code=code)
            for c in clients:
                sql = 'SELECT coalesce(x.id,NULL) FROM (a x JOIN b y ON x.id=y.id) WHERE x.id=$1'
                assert error_code(c.named_parse(sql, 'joined')) is None
                assert error_code(c.named_bind('joined', values=(b'1',))) is None
                events = c.named_execute()
                assert error_code(events) is None and rows(events) == [['1']], events
                c.sync()
            report['prepared_engines'] = 2
            compare('SELECT * FROM (SELECT 1) x', [['1']])
            compare('SELECT * FROM (SELECT 1) x(n)', [['1']])
            compare('SELECT * FROM (SELECT 1) x(n,m)', code='42P10')
            assert error_code(query(clients[1], 'SELECT * FROM (a JOIN b ON true) grouped')) == '0A000'
            nested = '(' * 65 + 'a JOIN b ON true' + ')' * 65
            assert error_code(query(clients[1], 'SELECT * FROM ' + nested)) == '54000'
            nested = '(' * 64 + 'a x JOIN b y ON x.id=y.id' + ')' * 64
            compare('SELECT coalesce(x.id,NULL) FROM ' + nested, [['1']])
            # Two individually bounded groups must not bypass total tree depth.
            chain = 'a t0' + ''.join(f' JOIN a t{n} ON true' for n in range(1, 34))
            tree = '(' + chain + ')' + ''.join(f' JOIN a t{n} ON true' for n in range(34, 66))
            assert error_code(query(clients[1], 'SELECT 1 FROM ' + tree)) == '54000'
            compare('SELECT 1', [['1']])
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
