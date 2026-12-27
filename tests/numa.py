"""NUMA capability and system view behavior on the pinned non-libnuma build."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check('SELECT pg_numa_available(), NOT pg_catalog.pg_numa_available()')
        check("SELECT 'pg_shmem_allocations_numa'::regclass::oid")
        check("SELECT relkind FROM pg_class WHERE relname = 'pg_shmem_allocations_numa'")
        for source in ['pg_shmem_allocations_numa', 'pg_get_shmem_allocations_numa()']:
            for prefix in ['', 'pg_catalog.']:
                table = prefix + source
                check(f'SELECT t.name, t.numa_node, t.size FROM {table} t LIMIT 0')
                check(f'SELECT * FROM {table}', 'XX000')
                check(f'SELECT count(*) FROM {table}', 'XX000')
                check(f'SELECT count(*) = 0 AS ok FROM {table}', 'XX000')
        check('SELECT pg_numa_available()')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-numa-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'NUMA observations matched PostgreSQL')


if __name__ == '__main__':
    main()
