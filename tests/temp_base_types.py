"""Compare numeric base modifiers across restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from regress_module import MODULE
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        if not restart:
            check(f"CREATE FUNCTION read_disk(cstring) RETURNS disk AS '{MODULE}', 'widget_in' LANGUAGE C IMMUTABLE STRICT")
            check(f"CREATE FUNCTION write_disk(disk) RETURNS cstring AS '{MODULE}', 'widget_out' LANGUAGE C IMMUTABLE STRICT")
            check("CREATE TYPE disk (internallength=24, input=read_disk, output=write_disk, alignment=double, "
                  "typmod_in=numerictypmodin, typmod_out=numerictypmodout)")
            check("CREATE TEMP TABLE invalid(d disk(4,2,1))", "22023")
            check("CREATE TEMP TABLE points(d disk(42,13))")
            check("INSERT INTO points VALUES ('(1,2,3)'), ('(-44,5.5,12)')")
            check("SELECT format_type(atttypid,atttypmod) FROM pg_attribute WHERE attrelid = 'points'::regclass AND attnum > 0")
            check("TABLE points")
            check("BEGIN")
            check("CREATE TEMP TABLE shapes (a disk,b disk)")
            check("INSERT INTO shapes VALUES (NULL,'(10,20,6)')")
            check("TABLE shapes")
            check("ROLLBACK")
            check("TABLE points")
            check("CREATE TABLE regions(k integer,d disk(7,-1))")
            check("INSERT INTO regions VALUES (4,'(2,3,4)')")
        check("SELECT atttypmod,format_type(atttypid,atttypmod) FROM pg_attribute WHERE attrelid='regions'::regclass AND attnum=2")
        check("SELECT d FROM regions")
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
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint, extra=["--regress-module", str(MODULE)])
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'temporary base observations matched PostgreSQL')
