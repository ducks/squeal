"""Compare cursor allocation and cache context rows with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT * FROM pg_backend_memory_contexts LIMIT 0")
        check("SELECT type,name,ident,level,total_bytes>=free_bytes FROM pg_backend_memory_contexts WHERE level=1")
        check("WITH contexts AS (SELECT * FROM pg_backend_memory_contexts) "
              "SELECT count(*)>1 FROM contexts c1,contexts c2 WHERE c2.name='CacheMemoryContext' "
              "AND c1.path[c2.level]=c2.path[c2.level]")
        check("BEGIN")
        check("DECLARE c CURSOR FOR SELECT left(a,10),b FROM "
              "(VALUES(repeat('x',512*1024),3),(repeat('y',512),2)) v(a,b) ORDER BY v.a DESC")
        check("FETCH 1 FROM c")
        check("SELECT type,name,total_bytes>0,total_nblocks,free_bytes>0,free_chunks "
              "FROM pg_backend_memory_contexts WHERE name='Caller tuples'")
        check("FETCH NEXT FROM c")
        check("CLOSE c")
        check("SELECT count(*) FROM pg_backend_memory_contexts WHERE name='Caller tuples'")
        check("ROLLBACK")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-cursor-memory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'cursor memory observations matched PostgreSQL')


if __name__ == '__main__':
    main()
