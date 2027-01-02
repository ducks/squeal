"""Check primary and unique index rebuilds."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE UNLOGGED TABLE volatile_keys(k int primary key, v int unique)")
        check("CREATE TEMP TABLE session_keys(k int primary key, v int unique)")
        for table in ["volatile_keys","session_keys"]:
            check(f"INSERT INTO {table} VALUES (1,3)")
            for index in [table+"_pkey", table+"_v_key"]:
                sql = f"SELECT oid,relfilenode,relpersistence FROM pg_class WHERE relname='{index}'"
                before, = rows(query(client, sql))
                check(f"REINDEX INDEX {index}")
                after, = rows(query(client, sql))
                assert before[0] == after[0] and before[1] != after[1], (before, after)
                results.append((sql, before[2], after[2]))
            check(f"INSERT INTO {table} VALUES (1,5)", "23505")
            check(f"INSERT INTO {table} VALUES (4,3)", "23505")
            check(f"DELETE FROM {table}")
        check("DROP TABLE session_keys")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'btree persistence observations matched PostgreSQL')
