"""Compare numeric and temporal multirange columns, btree scans and recovery with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            types = [(c['name'], c['oid'], c['modifier']) for e in events
                     if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP') for e in events if e['tag'] == 'E']
            records.append((sql, types if code is None else [], rows(events), errors))

        if not restart:
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
            statements = [s for s in path.read_text().splitlines()[98:166] if s.endswith(';')]
            assert len(statements) == 57
            for sql in statements:
                check(sql, "22000" if sql == 'select nummultirange(numrange(2.0, 1.0));' else None)
            statements = [s for s in path.read_text().splitlines()[582:620] if s.endswith(';')]
            assert len(statements) == 30
            for sql in statements:
                check(sql)
            check("CREATE TABLE pieces (id int, m nummultirange DEFAULT '{}')")
            check("INSERT INTO pieces (id) VALUES (1)")
            check("INSERT INTO pieces VALUES (2,NULL),(3,'{(,)}'),(4,'{[1,2)}'),"
                  "(5,'{[1,2),[4,5]}'),(6,'{[1,2),[3,6]}'),(7,'{[1,2],(2,5)}'),"
                  "(8,'{(1,2)}'),(9,'{[-Infinity,Infinity]}'),(10,'{[NaN,NaN]}'),"
                  "(11,'{(,1),(1,)}'),(12,'{[1.000000000000000001,2)}')")
            check("CREATE INDEX wrong ON pieces (m range_ops)", "42804")
            check("CREATE INDEX wrong ON pieces (id multirange_ops)", "42804")
            check("CREATE INDEX piece_order ON pieces (m pg_catalog.multirange_ops)")
            check("INSERT INTO pieces VALUES (13,'{[1,2),[4,5]}')")
            check("INSERT INTO pieces VALUES (14,'{[2,1]}')", "22000")
            check("BEGIN")
            check("UPDATE pieces SET m='{}' WHERE id=4")
            check("SELECT id,m FROM pieces WHERE m='{}' ORDER BY id")
            check("ROLLBACK")
            check("UPDATE pieces SET m=m - '{[0,1)}'::nummultirange WHERE id=3")
            check("DELETE FROM pieces WHERE id=13")
            check("CREATE TABLE merged AS SELECT range_agg(m) AS m FROM pieces WHERE id IN (4,5,6)")
            check("REINDEX INDEX piece_order")
            # Preserve a change to display scale even though SQL equality is unchanged.
            check("UPDATE pieces SET m='{[1.00,2.0),[4.000,5]}' WHERE id=5")
            check("CREATE TABLE calendar (id int, d datemultirange, t tsmultirange, z tstzmultirange)")
            check("INSERT INTO calendar VALUES (1,'{[2020-01-01,2020-02-01]}',"
                  "'{(,2021-02-03 12:34:56)}','{[2021-01-02 12:00:00+04,)}'),"
                  "(2,'{}',NULL,'{}'),(3,NULL,'{(,)}',NULL)")
            check("CREATE TABLE dates AS SELECT range_agg(daterange('2000-01-01','2000-01-02')) AS days FROM calendar")
        check("SELECT * FROM calendar ORDER BY id")
        check("SELECT days FROM dates")
        check("SELECT m FROM merged")
        check("SELECT id,m FROM pieces ORDER BY id")
        check("SELECT oid,opcmethod,opcname,opcfamily,opcintype,opcdefault FROM pg_opclass "
              "WHERE opcname='multirange_ops' AND opcmethod=403")
        check("SELECT oid,opfmethod,opfname FROM pg_opfamily WHERE opfname='multirange_ops' AND opfmethod=403")
        check("SELECT indclass,pg_get_indexdef(indexrelid,0,true) FROM pg_index "
              "WHERE indrelid='pieces'::regclass")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SET enable_indexonlyscan=off")
        check("EXPLAIN (COSTS OFF) SELECT id FROM pieces WHERE m >= '{[1,2)}' ORDER BY m DESC")
        check("EXPLAIN (COSTS OFF) SELECT id FROM pieces WHERE m = '{[1,2),[4,5]}'")
        check("EXPLAIN (COSTS OFF) SELECT id FROM pieces WHERE m = nummultirange(numrange(1,2))")
        check("EXPLAIN (COSTS OFF) SELECT * FROM nummultirange_test2 WHERE nmr=nummultirange(numrange(1.1,2.2))")
        check("SELECT * FROM nummultirange_test2 WHERE nmr='{[1.100,2.20)}'")
        check("SELECT indclass FROM pg_index WHERE indrelid='nummultirange_test2'::regclass")
        check("SELECT oid,opcmethod,opcname,opcfamily,opcintype,opcdefault FROM pg_opclass "
              "WHERE opcname='multirange_ops' AND opcmethod=405")
        check("SELECT oid,opfmethod,opfname FROM pg_opfamily WHERE opfname='multirange_ops' AND opfmethod=405")
        check("SELECT m FROM pieces ORDER BY m DESC")
        check("SELECT m FROM pieces ORDER BY m")
        for op in ['=', '<', '<=', '>', '>=', '<>']:
            for key in ['{}', '{[1,2)}', '{[1,2),[4,5]}', '{[NaN,NaN]}', '{(1,2)}']:
                check(f"SELECT id,m FROM pieces WHERE m {op} '{key}' ORDER BY m")
        for fmt in (0, 1):
            sql = "SELECT $1"
            records.append((sql, _conversation(client, sql, 4532, b'{[1,2),[2,3)}', 0, fmt)))
        if restart:
            check("DROP INDEX nummultirange_test2_hash_idx")
            check("CREATE INDEX hashed ON nummultirange_test2 USING hash (nmr multirange_ops)")
            check("INSERT INTO nummultirange_test2 VALUES ('{(,0),[1,2)}')")
            check("SELECT nmr FROM nummultirange_test2 WHERE nmr='{(,0.00),[1.0,2)}'")
            check("DROP INDEX piece_order")
            check("CREATE INDEX piece_order ON pieces(m)")
            check("SELECT id FROM pieces WHERE m='{[1.0,2),[4,5]}' ORDER BY id")
            check("SELECT nmr FROM nummultirange_test ORDER BY nmr")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='multirange-storage-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in [False, True]:
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            mismatches = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not mismatches, mismatches
            print(layout, len(actual), 'numeric and temporal multirange storage observations matched PostgreSQL')
