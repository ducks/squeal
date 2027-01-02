"""Compare point containment across restart."""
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
            check(f"CREATE FUNCTION inside_disk(point,disk) RETURNS bool AS '{MODULE}', 'pt_in_widget' LANGUAGE C STRICT")
            check("CREATE OPERATOR <@% (leftarg=point,rightarg=disk,procedure=inside_disk,commutator = >@%,negator = >=@%)")
        check("SELECT point '(1,2)' <@% disk '(0,0,3)', point '(1,2)' <@% disk '(0,0,1)'")
        check("SELECT point '(3,4)' <@% disk '(0,0,5)', point '(1,1)' <@% disk '(1,1,0)'")
        check("SELECT inside_disk(point '(2,1)', disk '(2,2,2)'),inside_disk(NULL::point,disk '(0,0,1)')")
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
            print(layout, len(actual), 'point widget observations matched PostgreSQL')
