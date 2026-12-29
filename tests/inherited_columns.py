"""Compare inherited column changes, merge notices, data and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server, StorageTest
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:2])
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            notices = [e['fields']['M'] for e in events if e['tag'] == 'N']
            results.append((sql, fields, rows(events), notices, code))

        def attrs(name):
            check(f"SELECT attname,attnum,atttypid FROM pg_attribute WHERE attrelid='{name}'::regclass "
                  "AND attnum>0 ORDER BY attnum")

        if not restart:
            script = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/create_misc.sql'
            commands = '\n'.join(line for line in script.read_text().splitlines()
                                 if not line.lstrip().startswith('--'))
            for sql in commands.split(';'):
                sql = sql.strip()
                if sql.startswith(('CREATE TABLE', 'INSERT INTO', 'ANALYZE', 'ALTER TABLE', 'UPDATE')):
                    check(sql)
            check("ALTER TABLE ONLY a_star RENAME COLUMN aa TO stale", "42P16")
            check("ALTER TABLE ONLY a_star ADD COLUMN stale text", "42P16")
            check("ALTER TABLE b_star RENAME COLUMN aa TO stale", "42P16")
            check("ALTER TABLE a_star RENAME COLUMN aa TO dd", "42701")
            check("ALTER TABLE a_star ADD COLUMN dd int", "42804")
            check("ALTER TABLE a_star ADD COLUMN aa int", "42701")
            check("ALTER TABLE a_star RENAME COLUMN missing TO mine", "42703")
            check("ALTER TABLE b_star ADD COLUMN tableoid int", "42701")
            check("ALTER TABLE a_star RENAME COLUMN aa TO xmin", "42701")
            check("ALTER TABLE a_star RENAME COLUMN ctid TO p", "0A000")
            check("BEGIN")
            check("ALTER TABLE a_star RENAME COLUMN a TO fresh")
            check("ALTER TABLE a_star ADD COLUMN flag bool")
            attrs('d_star')
            check("SELECT aa,fresh,flag FROM a_star ORDER BY aa")
            check("ROLLBACK")
            check("CREATE TABLE base (k int)")
            check("CREATE TABLE branch (label text) INHERITS (base)")
            check("CREATE TABLE leaf (extra int) INHERITS (branch)")
            check("INSERT INTO leaf VALUES (3,'shared',4)")
            check("ALTER TABLE base ADD COLUMN label text")
            check("ALTER TABLE base RENAME COLUMN label TO tag")
            check("SELECT * FROM base")
            check("INSERT INTO d_star (class,aa,a,dd) VALUES ('d',99,'new',5.0)")
        for table in ['a_star', 'b_star', 'c_star', 'd_star', 'e_star', 'f_star', 'leaf']:
            attrs(table)
            check(f"SELECT * FROM ONLY {table}")
        check("SELECT * FROM e_star")
        check("SELECT class,aa,a FROM a_star")
        check("SELECT * FROM base")
        if restart:
            check("ALTER TABLE a_star RENAME COLUMN a TO extra")
            check("ALTER TABLE b_star ADD COLUMN flag bool")
            check("UPDATE d_star SET flag=true WHERE aa=99")
            check("SELECT aa,extra,flag FROM b_star WHERE aa=99")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-inherited-columns-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left[0], str(left[1:])[:500], str(right[1:])[:500])
            if checkpoint == 1:
                def corrupt(catalog):
                    slots = catalog['tables']['d_star']['inherited_slots']
                    slots[0] = slots[1]

                storage = StorageTest()
                storage.rewrite_catalog_records(base / layout, 'checkpoint', corrupt)
                storage.fails_startup(base / layout, 'recover database')
                print('Rejected a checkpoint with conflicting inherited slots')
            print(layout, len(actual), 'inherited column observations matched PostgreSQL')


if __name__ == '__main__':
    main()
