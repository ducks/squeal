"""Check UTF8 JSONPath parsing, metadata and binary I/O against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, code, error['M'], error.get('D'), error.get('P')))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        for prefix in ['', '$.', 'strict $.foo.']:
            for value in [r'\u3042', r'\uaBcD', r'\ud83d\ude04\ud83d\udc36',
                          r'copyright \u00a9', r'\\u0000', r'\u{1f604}', r'\x41\xc9',
                          r'\b\f\r\t\n\v\/\q', r'a\"b', r'\u005c\u0022', '©あ雪', '']:
                check(f"""SELECT '{prefix}"{value}"'::jsonpath""")
            for value, code in [
                (r'\u','42601'), (r'\u00','42601'), (r'\u000g','42601'),
                (r'\u{}','42601'), (r'\u00a9\u12','42601'), (r'\u{110000}','42601'),
                (r'\ud83d\ud83d','22P02'), (r'\ude04\ud83d','22P02'),
                (r'\ud83dX','22P02'), (r'\ude04X','22P02'), (r'\ud83d\u0061','22P02'),
                (r'\u0000','22P05'), (r'\x00','22P05'), (r'\x1','42601'),
            ]:
                check(f"""SELECT '{prefix}"{value}"'::jsonpath""", code)
        for path in ['$', '$.foo.bar', '$.αβ', '$.null', '$."abc".xyz', '$.*',
                     'strict $.foo', 'lax $.foo', '$var.foo', r'$.\u00e9', '"foo".bar',
                     'null','true','false','1.200','1.2e3','-1.3','-0','+123']:
            check(f"SELECT '{path}'::jsonpath, jsonpath_in('{path}')::text")
        for path in ['$.', '$."oops', '$.1', 'hello', '01']:
            check(f"SELECT '{path}'::jsonpath", '42601')
        check("SELECT ''::jsonpath", '22P02')
        check("SELECT 4001::regproc, NULL::jsonpath")
        check(r"""SELECT pg_input_is_valid('"\u0000"', 'jsonpath')""")
        check(r"""SELECT * FROM pg_input_error_info('"\ud800"','jsonpath')""")
        check("CREATE TABLE paths (id int, p jsonpath)")
        check(r"""INSERT INTO paths VALUES (1,'strict $.item."a,b"'), (2,'"\ud83d\udc36"'), (3,NULL)""")
        for fmt, value in [(0, br'$.foo."\u3042"'), (1, b'\x01$.foo.bar')]:
            events = client.parse('SELECT $1, $2', [4072, 4072]) + client.describe('S')
            events += client.bind([value, None], [fmt], [1])
            assert not error_code(events), events
            events += client.describe('P') + client.execute()
            assert not error_code(events), events
            results.append(('prepared', fmt, frames(events)))
            client.sync()
        for value, code in [(b'', '08P01'), (b'\x02$', 'XX000')]:
            events = client.parse('SELECT $1', [4072])
            events += client.bind([value], [1], [1])
            assert error_code(events) == code, events
            error = next(e['fields'] for e in events if e['tag'] == 'E')
            results.append(('invalid binary', value, code, error['M']))
            client.sync()
        for sql in AFTER:
            check(sql)
    return results


AFTER = ["SELECT id,p FROM paths ORDER BY id"]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-jsonpath-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(sq.port)
            finally:
                sq.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                with closing(Client(sq.port)) as client:
                    for sql, _, values in expected[-len(AFTER):]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == values, events
            finally:
                sq.kill()
        print(len(expected), 'JSONPath observations matched PostgreSQL, including recovery')
