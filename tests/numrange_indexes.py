"""Compare numeric range B-tree and hash scans before and after recovery."""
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
            types = [(c['name'], c['oid'], c['modifier']) for e in events
                     if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, types, rows(events), code))

        if not restart:
            check("CREATE TABLE intervals (nr numrange)")
            check("CREATE INDEX intervals_tree ON intervals(nr)")
            check("INSERT INTO intervals VALUES ('[,)'),('[3,]'),('[,5)'),"
                  "(numrange(1.1,2.2)),('empty'),(numrange(1.7,1.7,'[]'))")
            for op in ['=', '<', '<=', '>', '>=']:
                for key in ["'empty'", "numrange(0.0,1.0,'[]')", "'[1.1,2.2)'"]:
                    check(f"SELECT * FROM intervals WHERE nr {op} {key}")
            check("EXPLAIN (COSTS OFF) SELECT * FROM intervals WHERE nr > 'empty'")
            check("EXPLAIN (COSTS OFF) SELECT * FROM intervals WHERE nr = 'empty'")
            check("DROP TABLE intervals")
        check('SET enable_seqscan = off')
        check('SET enable_bitmapscan = off')
        check('SET enable_indexonlyscan = off')
        check("SELECT oid,opcmethod,opcname,opcfamily,opcintype,opcdefault FROM pg_opclass "
              "WHERE opcname='range_ops' AND (opcmethod=403 OR opcmethod=405) ORDER BY oid")
        check("SELECT oid,opfmethod,opfname FROM pg_opfamily WHERE opfname='range_ops' "
              "AND (opfmethod=403 OR opfmethod=405) ORDER BY oid")
        if not restart:
            check("CREATE TABLE ordered (id int, nr numrange)")
            check("CREATE TABLE hashed (id int, nr numrange)")
            check("CREATE INDEX wrong ON ordered(id range_ops)", "42804")
            check("CREATE INDEX wrong ON hashed USING hash(id range_ops)", "42804")
            check("CREATE INDEX nr_order ON ordered(nr)")
            check("CREATE INDEX nr_hash ON hashed USING hash(nr)")
            for table in ('ordered', 'hashed'):
                check(f"INSERT INTO {table} VALUES (1,'[,)'),(2,'[3,]'),(3,'[,5)'),"
                      "(4,numrange(1.1,2.2)),(5,'empty'),(6,numrange(1.7,1.7,'[]')),"
                      "(7,'(1.1,2.2)'),(8,'[1.1,2.2)'),(9,NULL),(10,'[-0.0,1.00)'),"
                      "(11,'[1.1,2.2]'),(12,'[1.10000000000000000001,2.2)'),"
                      "(13,'[-Infinity,Infinity]'),(14,'[NaN,NaN]')")
                check("BEGIN")
                check(f"UPDATE {table} SET nr='empty' WHERE id=8")
                check(f"SELECT id FROM {table} WHERE nr='empty' ORDER BY id")
                check("ROLLBACK")
                check(f"UPDATE {table} SET nr='(1.1,3.0]' WHERE id=7")
                check(f"DELETE FROM {table} WHERE id=6")
            check('REINDEX INDEX nr_hash')
        for table in ('ordered', 'hashed'):
            check("SELECT indclass,pg_get_indexdef(indexrelid,0,true) FROM pg_index "
                  f"WHERE indrelid='{table}'::regclass")
            check(f"EXPLAIN (COSTS OFF) SELECT id FROM {table} WHERE nr=numrange(1.1,2.2)")
            for key in ["'empty'::numrange", "numrange(1.100,2.20)", "numrange(1.1,2.3)",
                        "'[0,1)'", "'(,)'", "'[3,)'", "'(,5)'", "'[NaN,NaN]'",
                        "'(1.1,3]'", "'[-Infinity,Infinity]'", "'[1.1,2.2]'",
                        "'[1.100000000000000000010,2.2)'"]:
                check(f"SELECT id,nr FROM {table} WHERE nr={key} ORDER BY id")
        check("EXPLAIN (COSTS OFF) SELECT id FROM ordered WHERE nr>'empty' ORDER BY nr")
        check("SELECT nr FROM ordered ORDER BY nr")
        check("SELECT nr FROM ordered ORDER BY nr DESC")
        for op in ['<', '<=', '>', '>=']:
            for key in ["'empty'", "numrange(1.1,2.2)", "'(1.1,2.2)'"]:
                check(f"SELECT nr FROM ordered WHERE nr {op} {key} ORDER BY nr")
        if restart:
            check("DROP INDEX nr_order")
            check("DROP INDEX nr_hash")
            check("CREATE INDEX nr_order ON ordered(nr pg_catalog.range_ops)")
            check("CREATE INDEX nr_hash ON hashed USING hash(nr range_ops)")
            check("SELECT id FROM hashed WHERE nr='[1.10,2.20)' ORDER BY id")
            check("SELECT nr FROM ordered WHERE nr>='[1.10,2.20)' ORDER BY nr")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-numrange-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'numeric range index observations matched PostgreSQL')
