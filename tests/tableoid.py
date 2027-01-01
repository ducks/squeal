"""Compare grouped table OIDs and wildcard projection through inherited scans with PostgreSQL."""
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
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        if not restart:
            check("CREATE TABLE inventory (id int, loc int, note text) PARTITION BY LIST (loc)")
            check("CREATE TABLE west PARTITION OF inventory FOR VALUES IN (1)")
            check("CREATE TABLE east PARTITION OF inventory FOR VALUES IN (2)")
            check("SELECT tableoid::regclass,count(*),sum(id) FROM inventory "
                  "GROUP BY tableoid ORDER BY tableoid::regclass::name")
            check("INSERT INTO inventory VALUES (1,1,'a'),(2,2,'b'),(3,1,'c')")
            check("CREATE TABLE parents (k int)")
            check("CREATE TABLE children (j int) INHERITS (parents)")
            check("INSERT INTO parents VALUES (1)")
            check("INSERT INTO children VALUES (2,7)")
        check("SELECT tableoid::regclass,count(*),sum(id) FROM inventory "
              "GROUP BY tableoid ORDER BY tableoid::regclass::name")
        check("SELECT tableoid::regclass,id % 2 = 0 AS is_even,count(*) "
              "FROM inventory GROUP BY 1,2 ORDER BY 1")
        check("SELECT p.tableoid::regclass, p.* FROM inventory p ORDER BY id")
        check("SELECT * FROM inventory WHERE tableoid = 'west'::regclass ORDER BY id")
        check("SELECT tableoid::regclass,* FROM ONLY inventory")
        check("SELECT id FROM inventory WHERE tableoid IS NULL ORDER BY id")
        check("SELECT id FROM inventory WHERE tableoid IS NOT NULL ORDER BY id")
        check("SELECT tableoid::regclass, * FROM east ORDER BY id")
        check("SELECT p.tableoid::regclass, p.* FROM parents AS p ORDER BY k")
        check("SELECT tableoid::regclass, * FROM ONLY parents ORDER BY k")
        check("SELECT count(*) FROM parents GROUP BY tableoid ORDER BY tableoid::regclass::name")
        check("SELECT count(*) FROM parents GROUP BY k HAVING count(tableoid)>0 ORDER BY k")
        check("SELECT tableoid FROM (SELECT * FROM parents) AS p", "42703")
        if restart:
            check("TRUNCATE inventory")
            check("INSERT INTO inventory SELECT i, 1, 'first' FROM generate_series(1,5000) i")
            check("INSERT INTO inventory SELECT i, 2, 'last' FROM generate_series(5001,10000) i")
            check("SELECT tableoid::regclass,count(*),sum(id) FROM inventory "
                  "GROUP BY tableoid ORDER BY tableoid::regclass::name")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-tableoid-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(expected), 'tableoid observations matched PostgreSQL')


if __name__ == '__main__':
    main()
