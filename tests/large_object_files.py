"""Compare large object files with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False,native=False):
    source=base/'source'/'in'
    dest=base/'scratch'/'result.txt'
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check(f"SELECT lo_import('{source}',333)")
            check(f"SELECT lo_export(333,'{dest}')")
            assert dest.read_bytes()==source.read_bytes()
            dest.unlink()
        check("SELECT lo_get(333,2038,36)")
        check("BEGIN READ ONLY")
        check(f"SELECT lo_import('{source}')","25006")
        check("ROLLBACK")
        check(f"SELECT lo_export(333,'{dest.parent}/missing/test.txt')","58P01")
        if native:
            for sql in (f"SELECT lo_import('{base}/outside')",f"SELECT lo_import('{base}/source/link')",f"SELECT lo_export(333,'{base}/outside.txt')"):
                assert error_code(query(client,sql))=="42501",sql
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        base=root
        (base/'scratch').mkdir()
        (base/'source').mkdir()
        (base/'source'/'in').write_bytes(bytes(range(256))*23)
        (base/'outside').write_bytes(b'outside')
        (base/'source'/'link').symlink_to(base/'outside')
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint,extra=['--copy-from-dir',str(base/'source'),'--copy-scratch-dir',str(base/'scratch')])
                try:
                    actual.extend(observe(server.port,restart,True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'large object file observations matched PostgreSQL')
