"""Check heap aliases."""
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
            check("CREATE ACCESS METHOD copyheap TYPE TABLE HANDLER heap_tableam_handler")
            check("CREATE ACCESS METHOD copygist TYPE INDEX HANDLER gisthandler")
            check("CREATE TABLE normal(a int) USING copyheap")
            check("INSERT INTO normal VALUES(7)")
            check("CREATE TABLE copied USING copyheap AS SELECT * FROM normal")
            check("CREATE TABLE wrong_am(a int) USING copygist","55000")
            check("CREATE TABLE root(x int) PARTITION BY list(x) USING copyheap")
            check("CREATE TABLE part PARTITION OF root FOR VALUES IN (1)")
        check("SELECT * FROM copied")
        check("SELECT relname,amname FROM pg_class c,pg_am a WHERE a.oid=c.relam AND a.amname='copyheap' ORDER BY relname")
        check("SELECT objid::regclass FROM pg_depend d,pg_am a WHERE a.oid=d.refobjid AND d.refclassid='pg_am'::regclass AND a.amname='copyheap' ORDER BY objid")
        check("DROP ACCESS METHOD copyheap","2BP01")
        if restart:
            check("DROP TABLE normal,copied,root")
            check("DROP ACCESS METHOD copyheap")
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
            print(layout, len(actual), 'heap aliases observations matched PostgreSQL')
