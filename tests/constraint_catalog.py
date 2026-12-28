"""PostgreSQL 18 constraint catalog, definition, identity and restart comparisons."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def inspect(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, record=True):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            if record:
                records.append((sql, fields, rows(events)))
            return rows(events)

        def ids():
            values = check("""SELECT conname, oid FROM pg_constraint
                WHERE conrelid IN ('mother'::regclass,'kid'::regclass)""", False)
            assert len(values) == len({r[1] for r in values})
            return dict(values)

        if not restart:
            check("CREATE TABLE mother (id integer PRIMARY KEY, val integer NOT NULL)")
            check("CREATE TABLE kid (x int, y int CONSTRAINT named_nn NOT NULL)")
            check("ALTER TABLE kid ADD CONSTRAINT positive CHECK (y > 0)")
            check("ALTER TABLE kid ADD CONSTRAINT limits CHECK (y > x)")
            check("CREATE UNIQUE INDEX y_idx ON kid (y)")
            check("SELECT conname FROM pg_constraint WHERE conrelid='kid'::regclass ORDER BY 1")
            check("ALTER TABLE kid ADD CONSTRAINT fk FOREIGN KEY (x) REFERENCES mother(id) ON DELETE CASCADE")
            before = ids()
            check("BEGIN")
            check("ALTER TABLE kid DROP CONSTRAINT fk")
            assert 'fk' not in ids()
            check("ALTER TABLE kid ADD CONSTRAINT fk FOREIGN KEY (x) REFERENCES mother(id)")
            rolled_back = ids()['fk']
            assert before['fk'] != rolled_back
            check("ROLLBACK")
            assert before == ids()
            check("ALTER TABLE kid DROP CONSTRAINT fk")
            check("ALTER TABLE kid ADD CONSTRAINT fk FOREIGN KEY (x) REFERENCES mother(id) ON DELETE SET NULL")
            now = ids()
            assert now['fk'] not in (rolled_back, before['fk'])
            assert all(now[k] == v for k,v in before.items() if k != 'fk')
            check('CREATE TABLE pair (a int, b int)')
            check('CREATE TABLE pending (a INTEGER PRIMARY KEY DEFERRABLE INITIALLY DEFERRED)')
            check('ALTER TABLE pair ADD CONSTRAINT pair_pk PRIMARY KEY (b,a)')
            check('CREATE TABLE parent_nn (z int NOT NULL)')
            check('CREATE TABLE child_nn () INHERITS (parent_nn)')
            check('CREATE TABLE child_explicit (z int NOT NULL) INHERITS (parent_nn)')
        check("SELECT 'pg_constraint'::regclass::oid, 'pg_constraint_oid_index'::regclass::oid")
        check("""SELECT conname, conrelid::pg_catalog.regclass AS ontable,
              pg_catalog.pg_get_constraintdef(oid,true) AS condef
              FROM pg_catalog.pg_constraint c
              WHERE confrelid IN (SELECT pg_catalog.pg_partition_ancestors('mother')
                                   UNION ALL VALUES ('mother'::pg_catalog.regclass))
                AND contype = 'f' AND conparentid = 0
              ORDER BY conname""")
        check("SELECT pg_get_constraintdef(0), pg_get_constraintdef(NULL::oid,true)")
        check("""SELECT conname,connamespace,contype,condeferrable,condeferred,conenforced,
            convalidated,conrelid::regclass,contypid,conindid::regclass,conparentid,
            confrelid::regclass,confupdtype,confdeltype,confmatchtype,conislocal,coninhcount,
            connoinherit,conperiod,conkey,confkey,pg_get_constraintdef(oid),
            pg_catalog.pg_get_constraintdef(oid,true) AS pretty FROM pg_catalog.pg_constraint
            WHERE conrelid IN ('mother'::regclass,'kid'::regclass,'pair'::regclass,'pending'::regclass,
            'child_nn'::regclass,'child_explicit'::regclass) ORDER BY conname""")
        check("""SELECT c.conname, a.attname, c.connoinherit,
            c.conislocal, c.coninhcount <> 0, c.convalidated
            FROM pg_catalog.pg_constraint c JOIN pg_catalog.pg_attribute a ON
            (a.attrelid = c.conrelid AND a.attnum = c.conkey[1])
            WHERE c.contype = 'n' AND c.conrelid = 'mother'::pg_catalog.regclass
            ORDER BY a.attnum""")
        check("""SELECT r.conname, pg_catalog.pg_get_constraintdef(r.oid,true)
            FROM pg_catalog.pg_constraint r WHERE r.conrelid='kid'::regclass
            AND r.contype='c' ORDER BY 1""")
        return records, ids()


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-constraints-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, _ = inspect(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual, identities = inspect(db.port)
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a[1] == b[1], (a[1], b[1])
            for x, y in zip(a[2], b[2], strict=True):
                assert x == y, (x, y)
        db = Server(base / 'native', base)
        try:
            restored, persistent = inspect(db.port, True)
            assert persistent == identities
            assert restored == expected[-len(restored):]
        finally:
            db.kill()
        print(len(actual), 'constraint catalog comparisons, OID checks and restart passed')


if __name__ == '__main__':
    main()
