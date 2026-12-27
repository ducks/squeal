"""Compare JSON field spans and strict Unicode decoding with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [tuple(e['fields'].get(k) for k in 'CMPDW') for e in events if e['tag'] == 'E']
            columns = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((sql, fields, [] if code else columns, params, rows(events)))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT octet_length('é雪'), char_length('é雪'), octet_length(NULL)")
        check("SELECT 1374::regproc")
        check(r"""SELECT '{"n":1e9999999999}'::json -> 'n'""")
        for ty in ['json', 'jsonb']:
            for doc, key in [
                (r'{"a": 1, "\u0061": "x\n\u00a9"}', "'a'"),
                (r'{"a": "\ud83d\ude04\ud83d\udc36"}', "'a'"),
                (r'{"a":  [ 1, 2.00, { "x": null } ]  }', "'a'"),
                (r'{"a":"\\u0000"}', "'a'"),
                (r'{"a":null}', "'a'"),
                (r'{"a":true}', "'b'"),
                ('[true, false, null]', '1'),
                ('[1, 2, "end"]', '-1'),
                ('[1, 2]', '-3'),
                ('[1, 2]', "'1'"),
                ('"scalar"', '0'),
                ('null', '-1'),
                ('{}', 'NULL'),
            ]:
                check(f"SELECT '{doc}'::{ty} -> {key}, '{doc}'::{ty} ->> {key}")
            check(f"""SELECT '{{"a":[1,{{"x":2}}]}}'::{ty} -> 'a' -> 1 ->> 'x'""")
            for malformed in [r'\u', r'\u00', r'\u000g']:
                check(f"""SELECT '"{malformed}"'::{ty}""", '22P02')
            for bad in [r'\ud800\ud800', r'\ud800X', r'\udc00', r'\ud800', r'\u0000']:
                check(f"""SELECT {ty} '{{"a":"{bad}"}}' -> 'a'""", '22P05' if bad == r'\u0000' else '22P02')
            check(f"""SELECT {ty} '{{\n"雪": "{"é" * 40}\\u0000"}}' ->> 'x'""", '22P05')
            sql = f'SELECT $1::{ty} -> $2, $1::{ty} ->> $2'
            record(sql, client.parse(sql) + client.describe('S'))
            record('bind', client.bind([br'{"a":"\u00a9"}', b'a'], results=[1]))
            record('execute', client.execute() + client.sync())
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-json-encoding-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(root / 'store', root)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'JSON encoding comparisons matched PostgreSQL')
