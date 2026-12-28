"""Compare synthetic role credentials, notifications, masking and persistence."""
from base64 import b64decode
import hashlib
import hmac
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None, *, sensitive=False):
            events = query(client, sql)
            assert error_code(events) == code, (len(seen), error_code(events))
            notices = [tuple(e['fields'].get(k) for k in 'SCMDH') for e in events if e['tag'] == 'N']
            data = rows(events)
            seen.append((notices, None if sensitive else data, code))
            return data

        def secret(name):
            return check(f"SELECT rolpassword FROM pg_authid WHERE rolname='{name}'",
                         sensitive=True)[0][0]

        def verify(value):
            scheme, params, keys = value.split('$')
            rounds, salt = params.split(':')
            stored, server = [b64decode(k, validate=True) for k in keys.split(':')]
            assert scheme == 'SCRAM-SHA-256' and rounds == '1024'
            assert len(b64decode(salt, validate=True)) == 16
            key = hashlib.pbkdf2_hmac('sha256', b'unit test', b64decode(salt), int(rounds))
            assert stored == hashlib.sha256(hmac.digest(key, b'Client Key', 'sha256')).digest()
            assert server == hmac.digest(key, b'Server Key', 'sha256')

        if not restarted:
            check("SHOW password_encryption")
            check("SET password_encryption='invalid'", "22023")
            check("SET scram_iterations=1024")
            check("CREATE USER viewer ENCRYPTED PASSWORD 'unit test'")
            first = secret('viewer')
            verify(first)
            check("ALTER ROLE viewer PASSWORD 'unit test'")
            second = secret('viewer')
            verify(second)
            assert first != second
            check("BEGIN")
            check("ALTER ROLE viewer PASSWORD NULL")
            assert secret('viewer') is None
            check("ROLLBACK")
            assert secret('viewer') == second
            check("ALTER USER viewer RENAME TO reader")
            assert secret('reader') == second
            check("SET password_encryption='md5'")
            check("CREATE ROLE helper PASSWORD 'dummy'")
            assert secret('helper') == 'md5' + hashlib.md5(b'dummyhelper').hexdigest()
            check("ALTER ROLE helper RENAME TO other")
            assert secret('other') is None
            check("ALTER ROLE other PASSWORD ''")
            assert secret('other') is None
            check("SET md5_password_warnings=off")
            check("ALTER ROLE other PASSWORD 'dummy'")
            check(f"ALTER ROLE other PASSWORD '{first}'")
            assert secret('other') == first
            check(r"SELECT regexp_replace('foo$12:more', '([a-z]+)\$(\d+):(.+)', '\2$\1:\4')")
        for name in ['reader','other']:
            verify(secret(name))
            check(f"SELECT rolpassword FROM pg_roles WHERE rolname='{name}'")
            if restarted:
                check(f"DROP ROLE {name}")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-role-passwords-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            actual = []
            for restart in [False, True]:
                db = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(db.port, restart))
                finally:
                    db.kill()
            for a, b in zip(expected, actual, strict=True):
                assert a == b, (a, b)
            for path in (base / layout).rglob('*'):
                if path.is_file():
                    assert b'unit test' not in path.read_bytes()
        print(len(expected), 'role password observations per layout matched PostgreSQL')


if __name__ == '__main__':
    main()
