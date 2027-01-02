"""Check access methods."""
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
            check("CREATE ACCESS METHOD localheap TYPE TABLE HANDLER heap_tableam_handler")
            check("CREATE ACCESS METHOD localgist TYPE INDEX HANDLER pg_catalog.gisthandler")
            check("CREATE ACCESS METHOD bad TYPE INDEX HANDLER int4in","42883")
            check("CREATE ACCESS METHOD bad TYPE INDEX HANDLER heap_tableam_handler","42809")
            check("CREATE ACCESS METHOD bad TYPE TABLE HANDLER bthandler","42809")
            check("CREATE ACCESS METHOD localheap TYPE TABLE HANDLER heap_tableam_handler","42710")
        check("SELECT amname,amhandler,amtype FROM pg_am ORDER BY amname")
        if restart:
            check("DROP ACCESS METHOD localheap")
            check("DROP ACCESS METHOD localgist")
            check("SELECT amname FROM pg_am ORDER BY amname")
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
            print(layout, len(actual), 'access methods observations matched PostgreSQL')
