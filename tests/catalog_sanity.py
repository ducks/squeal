"""Compare catalog sanity with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT attnum, attname, attstorage, atttypid::regtype FROM pg_attribute WHERE attrelid='pg_attribute'::regclass AND attnum>0 ORDER BY attnum")
        check("SELECT relname,reltoastrelid FROM pg_class WHERE relname IN ('pg_type','pg_proc','pg_class','pg_shdepend','pg_replication_origin') ORDER BY relname")
        check("SELECT conname, conkey, conindid FROM pg_constraint WHERE conrelid IN (1249,1259,2610,2611) AND contype='p' ORDER BY conname")
        check("SELECT * FROM pg_largeobject")
        check("SELECT * FROM pg_largeobject_metadata")
        check("SELECT * FROM pg_replication_origin")
        check("SELECT * FROM pg_shdepend WHERE objid=0")
        check("CREATE TABLE sample(a int,b text)")
        check("SELECT attname,attstorage FROM pg_attribute WHERE attrelid='sample'::regclass AND attnum>0 ORDER BY attnum")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'catalog sanity observations matched PostgreSQL')


if __name__ == '__main__':
    main()
