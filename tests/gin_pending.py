"""Compare GIN pending pages, vacuum and restart."""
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
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields if code is None else [], rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE records(id int[]) WITH (autovacuum_enabled=off)")
            check("CREATE INDEX rec_ids ON records USING gin(id) WITH (fastupdate=on,gin_pending_list_limit=4096)")
            check("SELECT pg_get_indexdef('rec_ids'::regclass)")
            check("ALTER INDEX rec_ids SET (gin_pending_list_limit=1)", "22023")
            check("ALTER INDEX rec_ids SET (fastupdate=bad)", "22023")
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("INSERT INTO records SELECT ARRAY[1,2,g] FROM generate_series(1,2000) g")
            check("SELECT gin_clean_pending_list('rec_ids')>10 AS many")
            check("INSERT INTO records VALUES ('{2,5}'),(NULL)")
            check("VACUUM records")
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("ALTER INDEX rec_ids SET (fastupdate=off)")
            check("INSERT INTO records VALUES ('{1,9}')")
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("BEGIN")
            check("ALTER INDEX rec_ids SET (fastupdate=on)")
            check("ROLLBACK")
            check("INSERT INTO records VALUES ('{1}')")
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("ALTER INDEX rec_ids SET (fastupdate=on)")
            check("INSERT INTO records VALUES ('{22}')")
        else:
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("SELECT gin_clean_pending_list('rec_ids')")
            check("SELECT gin_clean_pending_list('records')", "42809")
            check("CREATE TEMP TABLE local_items(a int[], b text[])")
            check("CREATE INDEX local_arrays ON local_items USING gin(a,b)")
            check("INSERT INTO local_items VALUES ('{1,9}','{x,y}')")
            check("SELECT gin_clean_pending_list('local_arrays') IS NOT NULL")
            check("SELECT gin_clean_pending_list('local_arrays')")
            check("DROP TABLE records")
    return records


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
            print(layout, len(actual), 'GIN pending list observations matched PostgreSQL')
