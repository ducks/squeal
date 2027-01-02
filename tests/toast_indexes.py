"""Compare TOAST chunk keys and index replacement across both rebuild modes."""
from contextlib import closing
from pathlib import Path
import tempfile

from search_path_reference import NamedClient
from storage import Server
from toast_catalog import execute, identity
from transaction_timeout_reference import reference


def snapshot(client):
    heap, toast = identity(client, 'documents')
    [(index, *metadata)] = execute(client,
        f"SELECT indexrelid,indisunique,indisprimary,indkey,indclass FROM pg_index WHERE indrelid={toast}")
    [(name, kind, node, method, count)] = execute(client,
        f"SELECT relname,relkind,relfilenode,relam,relnatts FROM pg_class WHERE oid={index}")
    assert name == f'pg_toast_{heap}_index' and kind == 'i', (name, kind)
    attributes = execute(client, f"SELECT attname,atttypid,attlen,attnotnull FROM pg_attribute WHERE attrelid={index} ORDER BY attnum")
    assert len(attributes) == 2, attributes
    metadata.append(attributes)
    return (heap, toast, index, node), [method, count, *metadata]


def observe(port):
    with closing(NamedClient(port)) as client:
        execute(client, "CREATE TABLE documents (id int PRIMARY KEY, body text)")
        first, metadata = snapshot(client)
        result = [metadata]
        for mode in ('', 'CONCURRENTLY'):
            execute(client, f"REINDEX TABLE {mode} documents")
            after, metadata = snapshot(client)
            result.extend([metadata, [a == b for a, b in zip(first, after, strict=True)]])
            first = after
        return result, (first, metadata)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected, _ = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
            try:
                actual, before = observe(server.port)
                assert actual == expected, (actual, expected)
            finally:
                server.kill()
            server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
            try:
                with closing(NamedClient(server.port)) as client:
                    assert snapshot(client) == before
            finally:
                server.kill()
            print(layout, 'TOAST index metadata and rebuilds matched PostgreSQL and survived restart')
