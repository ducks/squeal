"""Check session-local table resolution and rollback against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import copy, error_code, query
from extended_protocol_reference import Client
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    seen = []

    def check(client, sql, code=None):
        events = query(client, sql)
        assert error_code(events) == code, (sql, events)
        seen.append((sql, code, rows(events)))

    with closing(Client(port)) as a, closing(NamedClient(port)) as b:
        check(a, "CREATE TABLE shared (v text)")
        check(a, "INSERT INTO shared VALUES ('permanent')")
        check(a, "CREATE TEMP TABLE shared (v varchar(30))")
        check(a, "INSERT INTO shared VALUES ('private_sentinel_a')")
        check(b, "SELECT * FROM shared")
        if native:
            assert not error_code(b.named_parse("INSERT INTO shared VALUES ('hidden')", "before"))
            b.sync()
        check(b, "CREATE TEMPORARY TABLE shared (v text)")
        check(b, "INSERT INTO shared VALUES ('private_sentinel_b')")
        check(a, "SELECT * FROM shared")
        check(b, "SELECT * FROM shared")
        check(a, "SELECT * FROM public.shared")
        check(b, "SELECT * FROM pg_temp.shared")
        check(a, "CREATE TEMP TABLE shared (x int)", "42P07")
        check(a, "BEGIN")
        check(a, "UPDATE shared SET v='modified'")
        check(a, "SAVEPOINT before_drop")
        check(a, "DROP TABLE shared")
        check(a, "SELECT * FROM shared")
        check(a, "ROLLBACK TO before_drop")
        check(a, "SELECT * FROM shared")
        check(a, "ROLLBACK")
        check(a, "SELECT * FROM shared")
        check(a, "BEGIN")
        check(a, "CREATE TEMP TABLE discarded (n int)")
        check(a, "ROLLBACK")
        check(a, "SELECT * FROM discarded", "42P01")
        check(a, "BEGIN")
        check(a, "INSERT INTO public.shared VALUES ('committed')")
        check(a, "INSERT INTO shared VALUES ('private_sentinel_c')")
        check(a, "COMMIT")
        check(a, "SELECT * FROM shared ORDER BY v")
        check(a, "DROP TABLE shared")
        check(a, "SELECT * FROM shared ORDER BY v")
        check(b, "SELECT * FROM shared")
        check(b, "CREATE TEMP TABLE session_only (v int)")
        check(b, "VACUUM session_only")
        check(b, "CREATE INDEX hidden ON shared (v)")
        check(a, "SELECT * FROM session_only", "42P01")
        assert not error_code(copy(b, "shared", b"private_sentinel_copy\n"))
        check(b, "SELECT * FROM shared ORDER BY v")
        check(a, "SELECT * FROM shared ORDER BY v")
        if native:
            for sql in ["SELECT * FROM shared, public.shared AS persistent",
                        "CREATE TABLE leaked AS SELECT * FROM shared"]:
                assert error_code(query(b, sql)) == "0A000", sql
            assert error_code(b.named_bind("before")) == "0A000"
            b.sync()
            assert error_code(b.parse("INSERT INTO shared VALUES ('hidden')")) == "0A000"
            b.sync()
    with closing(Client(port)) as c:
        check(c, "SELECT * FROM shared ORDER BY v")
        check(c, "SELECT * FROM session_only", "42P01")
    return seen


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-temp-tables-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            root = base / layout
            sq = Server(root, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(sq.port, native=True)
            finally:
                sq.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            for path in root.rglob('*'):
                if path.is_file():
                    contents = path.read_bytes()
                    assert b'private_sentinel' not in contents and b'session_only' not in contents, path
            sq = Server(root, base, layout=layout, checkpoint=checkpoint)
            try:
                with closing(Client(sq.port)) as c:
                    for sql, code, values in expected[-2:]:
                        events = query(c, sql)
                        assert error_code(events) == code and rows(events) == values, events
            finally:
                sq.kill()
        print(len(expected), 'temporary table observations matched PostgreSQL across both WAL layouts')
