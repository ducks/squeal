"""Compare grouped and single range exclusions and backing GiST definitions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import Server, StorageTest
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            detail = None
            if code == '23P01' and sql.startswith('INSERT'):
                err = next(e['fields'] for e in events if e['tag'] == 'E')
                detail = err['M'], err['D']
            results.append((sql, fields, rows(events), code, detail))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        def book(room, speaker, start, end, code=None):
            check(f"INSERT INTO slots VALUES(int4range({room},{room},'[]'),"
                  f"int4range({speaker},{speaker},'[]'),"
                  f"'[2010-01-02 {start}, 2010-01-02 {end})')", code)

        check("SET DateStyle TO 'Postgres, MDY'")
        if not restart:
            check("CREATE TABLE slots(room int4range, EXCLUDE USING gist(room WITH =, "
                  "missing WITH &&))", "42703")
            check("CREATE TABLE slots(room int4range, speaker int4range, during tsrange,"
                  "EXCLUDE USING gist(room WITH =, during WITH &&),"
                  "EXCLUDE USING gist(speaker WITH =, during WITH &&))")
            book(123, 1, "10:00", "11:00")
            book(123, 2, "11:00", "12:00")
            book(123, 3, "10:10", "11:00", "23P01")
            book(124, 3, "10:10", "11:10")
            book(125, 1, "10:10", "11:00", "23P01")
            check("UPDATE slots SET room='[123,124)' WHERE room='[124,125)'", "23P01")
            check("DROP INDEX slots_room_during_excl", "2BP01")
            check("BEGIN")
            book(126, 4, "11:00", "12:00")
            check("ROLLBACK")
            check("INSERT INTO slots VALUES ('empty',NULL,'(,)'),(NULL,NULL,'(,)'),"
                  "(NULL,NULL,'(,)'),('empty',NULL,'empty'),('[123,125)',NULL,'(,)')")
            check("INSERT INTO slots VALUES ('empty',NULL,'(,)')", "23P01")
            # Force multiple GiST leaves and retain the same equality key
            # across leaf boundaries. NULL overlap keys cannot conflict.
            values = ",".join(f"('[0,1)','[{i},{i+1})')" for i in range(40))
            check("CREATE TABLE packed(k int4range, r int4range,"
                  " EXCLUDE USING gist(k WITH =, r WITH &&))")
            check("INSERT INTO packed VALUES " + values)
            check("INSERT INTO packed VALUES ('[0,1)',NULL),('[0,1)',NULL)")
            check("INSERT INTO packed VALUES ('[0,0]','[31,31]')", "23P01")
            check("UPDATE packed SET r='[50,51)' WHERE r='[31,32)'")
            check("INSERT INTO packed VALUES ('[0,0]','[31,31]')")
            check("DROP TABLE packed")
            check("CREATE TABLE ranges(r int4range, CONSTRAINT avoid EXCLUDE USING gist(r WITH &&))")
            check("INSERT INTO ranges VALUES ('[1,3)'),('[2,5)')", "23P01")
            check("INSERT INTO ranges VALUES ('(,1)'),('[1,2]'),('[3,)'),('empty'),('empty'),(NULL)")
            # A final-state-only check would allow this swap.
            check("UPDATE ranges SET r=CASE WHEN r='(,1)' THEN '[1,3)'::int4range "
                  "ELSE '(,1)'::int4range END WHERE r='(,1)' OR r='[1,3)'", "23P01")
            record("copy", copy(client, "ranges", b"empty\n[1,3)\n"), "23P01")
        check("SELECT conname,contype,conkey,pg_get_constraintdef(oid,true) FROM pg_constraint "
              "WHERE conrelid='slots'::regclass ORDER BY conname")
        check("SELECT indisexclusion,indkey,indclass,indnkeyatts,pg_get_indexdef(indexrelid,0,true) "
              "FROM pg_index WHERE indrelid='slots'::regclass ORDER BY indexrelid")
        book(125, 1, "10:10", "11:00", "23P01")
        check("SELECT count(*) FROM slots")
        check("SELECT count(*) FROM ranges")
        check("INSERT INTO ranges VALUES ('[1,1]')", "23P01")
        if restart:
            check("DELETE FROM ranges WHERE r='[1,3)'")
            check("INSERT INTO ranges VALUES ('[1,3)')")
            check("DROP TABLE ranges")
            check("DROP TABLE slots")
    return results


def corrupt_recovery(base):
    storage = StorageTest()
    for checkpoint, filename in [(1, 'checkpoint'), (1000, 'wal')]:
        root = base / filename
        server = Server(root, base, checkpoint=checkpoint, layout='append')
        try:
            storage.ok(server, "CREATE TABLE t(k int4range, r tsrange, "
                       "EXCLUDE USING gist(k WITH =, r WITH &&))")
            storage.ok(server, "INSERT INTO t VALUES ('[1,2)','(,2010-01-01)'),"
                       "('[1,2)','[2010-01-01,)')")
        finally:
            server.kill()

        def conflict(catalog):
            if "t" not in catalog["tables"]:
                return
            rows = catalog['tables']['t']['rows']
            if len(rows) == 2:
                rows[1][1] = rows[0][1]

        storage.rewrite_catalog_records(root, filename, conflict)
        storage.fails_startup(root, 'recover database')
    print('Conflicting checkpoint and WAL rows rejected')


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-range-exclusion-') as temp:
        base = Path(temp)
        corrupt_recovery(base)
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
        print(len(expected), 'range exclusion observations matched PostgreSQL')


if __name__ == '__main__':
    main()
