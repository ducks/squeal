"""Compare fixed-length regression base types across restart."""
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
            check("CREATE TABLE regions(d disk)")
            check("INSERT INTO regions VALUES ('(2,3,4)'), ('(-4,6.125,1.25)'), (NULL)")
            check("INSERT INTO regions VALUES ('(2,3)')", "22P02")
        check("SELECT typlen,typbyval,typalign,typstorage,typmodin,typmodout FROM pg_type WHERE typname='disk'")
        if not restart:
            check(f"CREATE FUNCTION read_words(cstring) RETURNS words AS '{MODULE}', 'int44in' LANGUAGE C IMMUTABLE STRICT")
            check(f"CREATE FUNCTION write_words(words) RETURNS cstring AS '{MODULE}', 'int44out' LANGUAGE C IMMUTABLE STRICT")
            check("CREATE TYPE words (internallength=16, input=read_words, output=write_words, "
                  "element=int4, category='x', preferred=true)")
            check("CREATE TABLE vectors(v words)")
            check("INSERT INTO vectors VALUES ('100,127,1000'),('123456, 127,-1000,6789'),('12,bad,3'),(NULL)")
        check("SELECT typlen,typbyval,typalign,typstorage,typelem,typcategory,typispreferred,typsubscript FROM pg_type WHERE typname='words'")
        check("SELECT v FROM vectors")
        check("SELECT d FROM regions")
        check("SELECT '(1000000,0.00001,1.234567)'::disk")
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
            print(layout, len(actual), 'fixed base type observations matched PostgreSQL')
