"""Compare PostgreSQL E-string values and scanner diagnostics over both protocols."""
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
            errors = [tuple(e['fields'].get(key) for key in 'CMPH')
                      for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), errors))

        for sql in [
            r"SELECT E'\u3042'",
            r"SELECT e'\x41\x42c', E'\xA', E'\xg', E'\x', E'\X41'",
            r"SELECT E'\xe3\x81\x82', E'\343\x81\202'",
            r"SELECT E'\uD800\uDC00', E'\udbff\udfff', E'\U0001F600'",
            r"SELECT E'\U0000D83D\uDE00', E'\ud83d\U0000de00', E'\U0010FFFF'",
            r"SELECT E'\u0041B\U00000043D', E'ä''\u3042\\u0041\'\n'",
            r"SELECT '\x41\u3042', E'\x41\u3042', U&'\0041\3042'",
            r"SELECT E'\401', E'\x1aB', E'\uFFFF', E'\uE000'",
        ]:
            record(sql, query(client, sql))
        for code, literals in [
            ('22025', [r'\u', r'\u061', r'\U0061', r'\uZZZZ', r'\ud800\u12']),
            ('42601', [r'\udb99', r'\udb99xy', r'\udb99\\', r'\udb99\u0061',
                       r'\U0000db99\U00000061', r'\udc00', r'\ud800\ud800',
                       r'\U002FFFFF', r'\Uffffffff', r'\u0000', r'\U00000000']),
            ('22021', [r'\x00', r'\000', r'\400', r'\x0a\xFF', r'\377', r'\x80',
                       r'\xc0\x80', r'\xE3\x81', r'\xe3xy', r'\xed\xa0\x80',
                       r'\xf4\x90\x80\x80', r'\x00\xff', r'\xff\x00']),
        ]:
            for literal in literals:
                sql = f"SELECT E'ä: {literal}'"
                record(sql, query(client, sql), code)
        for sql in ["SELECT E'unclosed", "SELECT E'unclosed\\", r"SELECT E'\ud800"]:
            record(sql, query(client, sql), '42601')
        sql = r"SELECT E'\u3042', E'\uD83D\uDE00', E'\x41'"
        record(sql, client.parse(sql) + client.bind([], results=[1]) + client.execute() + client.sync())
        sql = r"SELECT E'\u123'"
        record(sql, client.parse(sql) + client.sync(), '22025')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-escape-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'escape string observations matched PostgreSQL')
