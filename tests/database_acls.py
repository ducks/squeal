"""Check database ACL on PostgreSQL's simple query protocol."""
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
                results.append(frames(events))


        check("CREATE DATABASE acl_check TEMPLATE template0")
        check("BEGIN")
        check("UPDATE pg_database SET datacl = array_fill(makeaclitem(10,10,'USAGE',false), ARRAY[13]) WHERE datname = 'acl_check'")
        check("SELECT datacl[13] IS NOT NULL, datacl[14] IS NULL FROM pg_database WHERE datname='acl_check'")
        check("ROLLBACK")
        check("SELECT datacl IS NULL FROM pg_database WHERE datname='acl_check'")
        check("UPDATE pg_database SET datacl = array_fill(makeaclitem(0,10,'CONNECT',false), ARRAY[2]) WHERE datname = 'acl_check'")
        check("SELECT datacl[2] IS NOT NULL, datacl[3] IS NULL FROM pg_database WHERE datname='acl_check'")
        check("UPDATE pg_database SET datacl = NULL WHERE datname='acl_check'")
        check("DROP DATABASE acl_check")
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
        print(len(actual), 'database ACL checks matched PostgreSQL')
