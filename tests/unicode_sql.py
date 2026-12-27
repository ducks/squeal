"""Check Unicode normalization, assignment and escape strings against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import socket
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((label, fields if not code else [], rows(events), params, code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('SELECT \'x\' COLLATE "C"')
        check("SELECT unicode_version(), unicode_assigned(NULL), unicode_assigned('')")
        check("SELECT 4549::regproc, 4350::regproc, 4351::regproc, 6105::regproc")
        check(r"SELECT U&'ab''c\\x\00E4', u&'\D83D\DE00', U&'\+01F600'")
        check(r"SELECT unicode_assigned(U&'\+01FAE9'), unicode_assigned(U&'\+01FAEA'), "
              r"unicode_assigned(U&'\0378'), unicode_assigned(U&'\E000'), unicode_assigned(U&'\+10FFFF')")
        check("SELECT normalize(NULL), NULL IS NORMALIZED, NULL IS NOT NFD NORMALIZED")
        check("SELECT is_normalized('abc', 'no')", '22023')
        check('SELECT "normalize"(NULL, NULL), "normalize"(NULL, \'bad\')')
        check("SELECT unicode_assigned(1)", '42883')
        check("SELECT normalize('a', 'NFC')", '42601')
        for malformed in [r'\0000', r'\+110000', r'\D800', r'\DC00', r'\D800a', r'\23', r'\ZZZZ']:
            check(f"SELECT U&'{malformed}'", '42601')
        check("SELECT col.column1, col.column2 FROM (VALUES (1,'a'), (1,'a'), (3,'b')) col ORDER BY 1")
        for form in ['NFC', 'NFD', 'NFKC', 'NFKD']:
            check(f"SELECT num, normalize(val,{form}), val IS {form} NORMALIZED, "
                  f"val IS NOT {form} NORMALIZED, is_normalized(val,'{form.lower()}') "
                  r"FROM (VALUES (1,U&'\0061\0308'), (2,'ä'), (3,'ⓑ'), (4,U&'\AC01'), "
                  r"(5,U&'\1100\1161\11A7'), (6,U&'\FB01'), (7,U&'a\0315\0300'), "
                  "(8,''), (9,NULL), (10,'ﷺ')) AS vals (num,val) ORDER BY num")
        for stmt, values, formats in [
            ('SELECT normalize($1, NFC)', ['é'.encode()], [0]),
            ('SELECT $1 IS NOT NFKC NORMALIZED', ['ⓑ'.encode()], [1]),
            ('SELECT is_normalized($1, $2)', ['한'.encode(), b'nfD'], [1, 0]),
            ('SELECT unicode_assigned($1)', [None], [1]),
        ]:
            record(stmt, client.parse(stmt) + client.describe('S'))
            record('bind', client.bind(values, formats=formats, results=[1]))
            record('execute', client.execute() + client.sync())
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-unicode-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            server = Server(base / 'store', base)
            try:
                expected, actual = observe(pg.port), observe(server.port)
                for a, b in zip(expected, actual, strict=True):
                    assert a == b, (a, b)
                print(len(expected), 'Unicode observations matched PostgreSQL')
            finally:
                server.kill()
        finally:
            pg.kill()


if __name__ == '__main__':
    main()
