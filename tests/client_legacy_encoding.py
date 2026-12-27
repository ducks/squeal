"""Compare non-UTF8 client encodings using raw PostgreSQL response bytes."""
from contextlib import closing
from pathlib import Path
import struct
import tempfile

from client_encoding import EncodingClient
from copy_cases import error_code
from extended_transaction_reference import exact
from storage import Server
from transaction_timeout_reference import reference


def simple(client, raw):
    client.send('Q', raw + b'\0')
    observations = []
    while True:
        tag = exact(client.sock, 1)
        size, = struct.unpack('!I', exact(client.sock, 4))
        assert 4 <= size <= 1048576
        body = exact(client.sock, size - 4)
        if tag == b'E':
            fields = {field[:1]: field[1:] for field in body.split(b'\0') if field}
            observations.append((tag, fields[b'C'], fields[b'M']))
        elif tag == b'T':
            # Skip relation OIDs and attribute numbers, which are server-specific.
            count, = struct.unpack('!H', body[:2])
            body = body[2:]
            for _ in range(count):
                name, body = body.split(b'\0', 1)
                observations.append((tag, name, body[6:18]))
                body = body[18:]
        elif tag in (b'D', b'S', b'C', b'Z'):
            observations.append((tag, body))
        if tag == b'Z':
            return observations


def compare(pg, sq, alias, name, codec, value):
    with closing(EncodingClient(pg, alias)) as a, closing(EncodingClient(sq, alias)) as b:
        for client in (a, b):
            assert error_code(client.initial) is None, client.initial
            statuses = [bytes.fromhex(e['body_hex']) for e in client.initial if e['tag'] == 'S']
            assert b'client_encoding\0' + name.encode() + b'\0' in statuses
        count = 0

        def check(sql, code=None):
            nonlocal count
            raw = sql if isinstance(sql, bytes) else sql.encode(codec)
            expected, actual = [simple(c, raw) for c in (a, b)]
            if code:
                assert [e[1] for e in expected if e[0] == b'E'] == [code], (sql, expected)
                if isinstance(sql, str) and 'RETURNING' in sql:
                    # A failed autocommit write can fail before its RowDescription.
                    expected = [e for e in expected if e[0] != b'T']
                    actual = [e for e in actual if e[0] != b'T']
            else:
                assert all(e[0] != b'E' for e in expected), (sql, expected)
            assert expected == actual, (sql, expected, actual)
            count += 1

        check('SHOW client_encoding')
        check(f"""SELECT '{value}' AS "{value}", NULL, 123""")
        check('CREATE TABLE letters (v text)')
        check(f"INSERT INTO letters VALUES ('{value}') RETURNING v")
        check('SELECT v, char_length(v) FROM letters')
        check('SET client_encoding TO UTF8')
        check('SELECT v FROM letters')
        check('RESET client_encoding')
        check('SELECT v FROM letters')
        check('BEGIN')
        check('SET LOCAL client_encoding TO UTF8')
        check('SELECT v FROM letters')
        check('COMMIT')
        check('SHOW client_encoding')
        check('BEGIN')
        check('SET client_encoding TO UTF8')
        check('ROLLBACK')
        check('SHOW client_encoding')
        check(r"SELECT U&'\+01f600'", b'22P05')
        check(r"INSERT INTO letters VALUES (U&'\+01f600') RETURNING v", b'22P05')
        check('SELECT v FROM letters')
        if name == 'EUC_JP':
            check(b"SELECT '\xe3\x81\x82'", b'22021')
            check(r"SELECT U&'\00a6', U&'\ffe4', U&'\9ed1', U&'\2160'")
        check('SET client_encoding TO UTF8')
        check(r"INSERT INTO letters VALUES (U&'\+01f600')")
        check(f"SELECT set_config('client_encoding','{name}',false)")
        check("SELECT v FROM letters", b'22P05')
        check(r"DELETE FROM letters WHERE v = U&'\+01f600' RETURNING v", b'22P05')
        check('SET client_encoding TO UTF8')
        check('SELECT v FROM letters')
        check('DROP TABLE letters')
        check('RESET ALL')
        check('SHOW client_encoding')
        check('BEGIN')
        check(r"SELECT U&'\+01f600'", b'22P05')
        check('ROLLBACK')
        assert error_code(b.parse('SELECT 1')) == '0A000'
        assert b.sync()[-1]['status'] == 'I'
        check('SET client_encoding TO UTF8')
        assert error_code(b.parse('SELECT 1')) is None
        b.sync()
        print(name, count, 'simple queries matched PostgreSQL and extended guard recovered')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-client-encoding-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            server = Server(root / 'store', root)
            try:
                compare(pg.port, server.port, 'iso-8859-1', 'LATIN1', 'latin1', 'café\u0080ÿ')
                compare(pg.port, server.port, 'euc-jp', 'EUC_JP', 'euc_jp', '東京あｱ')
            finally:
                server.kill()
        finally:
            pg.kill()
