"""Compare large object descriptors with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("SELECT lo_from_bytea(72,'abcdefgh')")
            check("CREATE TABLE stash(id oid, fd integer)")
            check("INSERT INTO stash VALUES (72,NULL)")
        check("BEGIN")
        check("UPDATE stash SET fd=lo_open(id,393216)")
        for call in ("lo_tell(fd)","lo_lseek(fd,2,0)","loread(fd,3)","lowrite(fd,'XYZ')","lo_lseek(fd,-2,2)","loread(fd,4)","lo_lseek64(fd,4294967296,0)","lowrite(fd,'cloud')","lo_tell64(fd)","lo_lseek64(fd,-5,1)","loread(fd,8)","lo_truncate64(fd,5000000000)","lo_lseek64(fd,0,2)","lo_truncate(fd,11)","lo_lseek(fd,0,0)","loread(fd,15)","lo_close(fd)"):
            check(f"SELECT {call} FROM stash")
        check("COMMIT")
        check("SELECT lo_close(0)","42704")
        check("BEGIN")
        check("SELECT lo_open(72,262144)")
        check("SELECT lowrite(0,'X')","55000")
        check("ROLLBACK")
        check("BEGIN")
        check("SAVEPOINT a")
        check("SELECT lo_open(72,262144)")
        check("ROLLBACK TO a")
        check("SELECT lo_close(0)","42704")
        check("ROLLBACK")
        check("SELECT lo_get(72)")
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
            print(layout, len(actual), 'large object descriptor observations matched PostgreSQL')
