"""Check heap schema eligibility and the lifetime of catalog TOAST links."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def execute(client, sql):
    events = query(client, sql)
    assert error_code(events) is None, (sql, events)
    return rows(events)


def identity(client, name):
    [(heap, toast)] = execute(client,
        f"SELECT oid,reltoastrelid FROM pg_class WHERE oid='{name}'::regclass")
    assert heap != toast and toast != '0', (heap, toast)
    assert execute(client, f"SELECT relname, relkind, relnamespace FROM pg_class WHERE oid={toast}") == [
        [f'pg_toast_{heap}', 't', '99']]
    return heap, toast


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            results.append((sql, execute(client, sql)))

        schemas = {
            'fixed_heap': 'id int, flag boolean, label name, key uuid',
            'bounded_chars': 'label varchar(501)',
            'large_chars': 'label varchar(502)',
            'mixed_chars': 'a char(250), b varchar(251)',
            'bounded_bits': 'flags bit(16000)',
            'large_bits': 'flags varbit(16001)',
            'bounded_number': 'v numeric(210,10)',
            'large_numbers': ','.join(f'n{i} numeric(1000)' for i in range(4)),
            'plain_query': 'q tsquery',
            'long_text': 'v text',
            'unbounded_number': 'v numeric',
            'blob_heap': 'v bytea',
            'array_heap': 'v int[]',
            'shape_heap': 'v polygon',
            'virtual_skip': 'label varchar(500), id int, v int GENERATED ALWAYS AS (id * 2) VIRTUAL',
        }
        for name, columns in schemas.items():
            check(f'CREATE TABLE {name} ({columns})')
        check("CREATE TABLE short_opt (v varchar(12)) WITH (toast.vacuum_truncate=false)")
        check("CREATE TABLE inherited_heap (k int) INHERITS (long_text)")
        check("CREATE TABLE copied_heap AS SELECT 'abc'::text AS v")
        check("CREATE TABLE parent_heap (k int, v text) PARTITION BY RANGE(k)")
        check("CREATE TABLE leaf_heap PARTITION OF parent_heap FOR VALUES FROM (0) TO (10)")
        check("SELECT relname, reltoastrelid <> 0 AS has_toast_table FROM pg_class "
              "WHERE relnamespace=2200 ORDER BY relname")
        check("SELECT attname,attstorage FROM pg_attribute WHERE attrelid='bounded_number'::regclass AND attnum>0")
        first = identity(client, 'long_text')
        check("ALTER TABLE long_text SET (toast.vacuum_truncate=false)")
        check("ALTER TABLE long_text RESET (toast.vacuum_truncate)")
        assert identity(client, 'long_text') == first
        check("BEGIN")
        check("CREATE TABLE transient_heap (v text)")
        transient = identity(client, 'transient_heap')
        check("ROLLBACK")
        check("CREATE TABLE replacement_heap (v text)")
        replacement = identity(client, 'replacement_heap')
        assert set(replacement).isdisjoint(transient)
        check("DROP TABLE replacement_heap")
        for oid in (transient[1], replacement[1]):
            assert not execute(client, f"SELECT oid FROM pg_class WHERE oid={oid}")
        stable = [identity(client, name) for name in ('long_text', 'inherited_heap', 'leaf_heap')]
        assert len({oid for pair in stable for oid in pair}) == 6
    return results, stable


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-toast-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, _ = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual, before = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        server = Server(base / 'native', base)
        try:
            with closing(NamedClient(server.port)) as client:
                assert [identity(client, name) for name in ('long_text', 'inherited_heap', 'leaf_heap')] == before
        finally:
            server.kill()
        print(len(actual), 'TOAST catalog observations matched PostgreSQL and links survived restart')
