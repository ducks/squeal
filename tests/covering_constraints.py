"""Compare covering key creation, adoption and recovery with PostgreSQL."""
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
            check("CREATE TABLE sites (id int, v int, p box, CONSTRAINT pair PRIMARY KEY(id,v) INCLUDE(p))")
            check("CREATE TABLE logs (id int, v int, note text, UNIQUE(id) INCLUDE(note,v))")
            check("CREATE TABLE attached (id int, v int)")
            check("CREATE UNIQUE INDEX other_key ON attached(id) INCLUDE(v)")
            check("ALTER TABLE attached ADD PRIMARY KEY USING INDEX other_key")
            check("CREATE TABLE ex (id int, n int, EXCLUDE USING btree (id WITH =) INCLUDE(n))")
            check("INSERT INTO sites VALUES (1,2,NULL)")
            check("INSERT INTO logs VALUES (1,2,NULL)")
            check("INSERT INTO ex VALUES (1,2)")
        for table in ['sites', 'logs', 'attached','ex']:
            check("SELECT conname,contype,conkey,pg_get_constraintdef(oid) FROM pg_constraint "
                  f"WHERE conrelid='{table}'::regclass AND contype IN ('p','u','x')")
            check("SELECT indisunique,indisprimary,indisexclusion,indkey,pg_get_indexdef(indexrelid) "
                  f"FROM pg_index WHERE indrelid='{table}'::regclass")
        check("INSERT INTO sites VALUES (1,2,box('3,3,4,4'))","23505")
        check("INSERT INTO logs VALUES (1,9,'more')","23505")
        check("INSERT INTO ex VALUES (1,9)","23P01")
        check("INSERT INTO attached VALUES (NULL,3)","23502")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-covering-constraints-') as temp:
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
        print(len(expected), 'covering constraint observations matched PostgreSQL')


if __name__ == '__main__':
    main()
