"""Compare DROP resolution of access methods, operator families and global names."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        for kind in ["ACCESS METHOD", "EXTENSION", "LANGUAGE"]:
            check(f"DROP {kind} gone", "42704")
            check(f"DROP {kind} IF EXISTS gone")
        for kind in ["CLASS", "FAMILY"]:
            check(f"DROP OPERATOR {kind} missing_ops USING btree", "42704")
            check(f"DROP OPERATOR {kind} IF EXISTS missing_ops USING btree")
            check(f"DROP OPERATOR {kind} IF EXISTS missing_ops USING unknown_am", "42704")
            check(f"DROP OPERATOR {kind} IF EXISTS vanished.text_ops USING btree")
        check("DROP COLLATION IF EXISTS gone.xyz")
        check("DROP DOMAIN IF EXISTS gone.xyz")
        check("BEGIN")
        check("DROP ACCESS METHOD IF EXISTS absent_method")
        check("SELECT 1")
        check("ROLLBACK")
        if native:
            for sql in ["DROP ACCESS METHOD IF EXISTS btree",
                        "DROP OPERATOR CLASS IF EXISTS int4_ops USING btree",
                        "DROP OPERATOR FAMILY IF EXISTS integer_ops USING btree",
                        "DROP LANGUAGE IF EXISTS sql",
                        "DROP EXTENSION IF EXISTS plpgsql"]:
                events = query(client, sql)
                assert error_code(events) == "0A000", (sql, events)
    return records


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
            actual = observe(server.port, True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), "catalog drop observations matched PostgreSQL")
