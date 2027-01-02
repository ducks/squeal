"""Compare composite type mismatch modes and access checks."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('H'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        check("CREATE TYPE packet AS (a int, b text)")
        check("DECLARE c SCROLL CURSOR WITH HOLD FOR SELECT ROW(11,'old')::packet")
        check("ALTER TYPE packet ALTER ATTRIBUTE a TYPE int")
        check("SHOW composite_type_mismatch")
        check("SET composite_type_mismatch=warn")
        check("FETCH FIRST FROM c")
        check("BEGIN")
        check("SET LOCAL composite_type_mismatch=disabled")
        check("FETCH FIRST FROM c")
        check("ROLLBACK")
        check("SHOW composite_type_mismatch")
        check("FETCH FIRST FROM c")
        check("SET composite_type_mismatch=disabled")
        check("FETCH FIRST FROM c")
        check("RESET composite_type_mismatch")
        check("FETCH FIRST FROM c", "22P07")
        check("CLOSE c")
        check("CREATE ROLE non_admin")
        check("SET ROLE non_admin")
        check("SET composite_type_mismatch=disabled", "42501")
        check("RESET ROLE")
        check("DROP ROLE non_admin")
        check("DROP TYPE packet")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / "store", root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), "composite mismatch observations matched PostgreSQL")
