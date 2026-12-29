"""Check database ownership on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                results.append(frames(e for e in events if e['tag'] != 'S'))

        check("BEGIN")
        check("CREATE DATABASE cannot_run_here", "25001")
        check("ROLLBACK")
        check("CREATE DATABASE db_init ENCODING utf8 LC_COLLATE 'C' LC_CTYPE 'C' TEMPLATE template0")
        check("CREATE DATABASE db_init", "42P04")
        check("ALTER DATABASE db_init RENAME TO db_final")
        check("ALTER DATABASE db_final CONNECTION LIMIT 17")
        check("SELECT datconnlimit + 0 FROM pg_database WHERE datname='db_final'")
        check("CREATE ROLE from_owner")
        check("CREATE ROLE to_owner")
        check("ALTER DATABASE db_final OWNER TO from_owner")
        check("GRANT to_owner TO from_owner")
        check("SET ROLE from_owner")
        check("ALTER DATABASE db_final OWNER TO to_owner", "42501")
        check("REASSIGN OWNED BY from_owner TO to_owner", "42501")
        check("RESET ROLE")
        check("ALTER ROLE from_owner CREATEDB")
        check("SET ROLE from_owner")
        check("REASSIGN OWNED BY from_owner TO to_owner")
        check("RESET ROLE")
        check("SELECT datdba::regrole FROM pg_database WHERE datname='db_final'")
        check("DROP ROLE to_owner", "2BP01")
        check("DROP DATABASE db_final")
        check("DROP ROLE from_owner")
        check("DROP ROLE to_owner")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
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
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'database ownership checks matched PostgreSQL')
