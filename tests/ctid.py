"""Compare tuple addresses, heap holes and snapshots with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        if not restart:
            check("CREATE TABLE heap_data (id int, note text)")
            check("CREATE VIEW addresses AS SELECT ctid,id FROM heap_data")
            check("INSERT INTO heap_data SELECT i,repeat('x',100) FROM generate_series(1,200) s(i)")
            check("SELECT min(ctid),max(ctid) FROM heap_data")
            check("SELECT ctid,id FROM heap_data WHERE id IN (1,2,51,52,53,54,106,107,199)")
            check("DELETE FROM heap_data WHERE ctid='(0,2)' OR ctid='(1,3)'")
            check("UPDATE heap_data SET id=999 WHERE ctid='(0,1)'")
            check("INSERT INTO heap_data VALUES (2000, 'last')")
        check("SELECT ctid,id FROM heap_data WHERE id IN (1,2,3,52,53,54,55,56,999,2000)")
        check("SELECT ctid,id FROM addresses WHERE id=999")
        check("SELECT ctid,h.* FROM heap_data h WHERE id=2000")
        check("SELECT h.ctid,* FROM heap_data h WHERE id=999")
        check("BEGIN")
        check("DELETE FROM heap_data WHERE ctid < '(1,5)'")
        check("SELECT min(ctid),max(ctid) FROM heap_data")
        check("ROLLBACK")
        check("VACUUM heap_data")
        check("SELECT min(ctid),max(ctid) FROM heap_data")
        if restart:
            check("TRUNCATE heap_data")
            check("INSERT INTO heap_data VALUES (1,NULL)")
            check("SELECT ctid,* FROM heap_data")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-ctid-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'CTID observations matched PostgreSQL')
