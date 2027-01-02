"""Check storage identity lookups."""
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
            check("CREATE TABLE files(k int primary key)")
            check("CREATE TABLE file_root(k int) PARTITION BY RANGE(k)")
        check("CREATE TEMP TABLE private_file(k int)")
        check("SELECT relpersistence, pg_filenode_relation(reltablespace,pg_relation_filenode(oid)) FROM pg_class WHERE relname='private_file'")
        check("SELECT pg_relation_filenode('private_file') IS NOT NULL")
        check("SELECT pg_relation_filenode('file_root')")
        check("SELECT pg_filenode_relation(NULL::oid, 42::oid)")
        check("SELECT pg_filenode_relation(0::oid,pg_relation_filenode('files'))")
        check("SELECT pg_filenode_relation(0::oid,pg_relation_filenode('files_pkey'))")
        check("REINDEX INDEX CONCURRENTLY files_pkey")
        check("SELECT pg_filenode_relation(0::oid,pg_relation_filenode('files_pkey'))")
        check("DROP TABLE private_file")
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
            print(layout, len(actual), 'filenode observations matched PostgreSQL')
