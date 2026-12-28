"""Compare box overlap exclusions and backing GiST definitions with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("CREATE TABLE zones (id int, p box, EXCLUDE USING gist(p WITH &&) INCLUDE (id))")
            check("INSERT INTO zones VALUES (1,'(0,0),(1,1)'),(2,'(1,1),(2,2)')","23P01")
            check("SELECT count(*) FROM zones")
            check("INSERT INTO zones VALUES (1,'(0,0),(1,1)'),(2,'(3,3),(4,4)'),(3,NULL),(4,NULL)")
            check("UPDATE zones SET p='(1,1),(3,3)' WHERE id=2","23P01")
            check("DROP INDEX zones_p_id_excl","2BP01")
        check("SELECT conname,contype,conkey,pg_get_constraintdef(oid,true) FROM pg_constraint "
              "WHERE conrelid='zones'::regclass")
        check("SELECT indisexclusion,pg_get_indexdef(indexrelid,0,true) FROM pg_index "
              "WHERE indrelid='zones'::regclass")
        check("INSERT INTO zones VALUES (9,'(0,0),(4,4)')","23P01")
        check("SELECT * FROM zones ORDER BY id")
        if restart:
            check("DELETE FROM zones WHERE id=1")
            check("INSERT INTO zones VALUES (1,'(0,0),(1,1)')")
            check("DROP TABLE zones")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-gist-exclusion-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'GiST exclusion observations matched PostgreSQL')


if __name__ == '__main__':
    main()
