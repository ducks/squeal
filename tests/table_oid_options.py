"""Check table OID settings."""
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

        for setting in ["oids","oids=true","oids=ON","oids=1"]:
            check(f"CREATE TABLE bad_oid() WITH ({setting})","0A000")
        check("CREATE TABLE bad_oid() WITH (oids='yes')","42601")
        for setting in ["WITHOUT OIDS","WITH (oids=false)","WITH (oids=off)","WITH (oids=0)"]:
            check(f"CREATE TEMP TABLE clean() {setting}")
            check("DROP TABLE clean")
        if not restart:
            check("CREATE TABLE durable(k int) WITH (oids=false,fillfactor=80)")
        check("SELECT reloptions FROM pg_class WHERE relname='durable'")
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
            print(layout, len(actual), 'table OID observations matched PostgreSQL')
