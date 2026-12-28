"""Verify session and transaction scan preferences against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def compare(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events[:3])
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for event in events if event['tag'] == 'T' for c in event['columns']]
            tags = [event['command'] for event in events if event['tag'] == 'C']
            results.append((sql, columns, rows(events), tags))

        def check(body):
            compare('EXPLAIN (COSTS OFF) SELECT ' + body)
            compare('SELECT ' + body)

        if not restart:
            compare('CREATE TABLE probes (id int PRIMARY KEY, tag int, v text)')
            compare('CREATE INDEX tag_idx ON probes (tag)')
            compare("INSERT INTO probes VALUES (3,7,'c'),(1,3,'a'),(4,2,'d'),(2,9,'b')")
            compare('ANALYZE probes')
            compare('CREATE TABLE many (id int PRIMARY KEY, v text)')
            compare("INSERT INTO many SELECT i, 'a' FROM generate_series(1200,1,-1) i")
            compare('ANALYZE many')
            compare("CREATE TYPE tint AS ENUM ('z','b','a')")
            compare('CREATE TABLE colors (t tint, num int)')
            compare("INSERT INTO colors VALUES ('a',3),('z',1),(NULL,0),('b',2)")
            compare('CREATE UNIQUE INDEX colors_bt ON colors (t)')
            compare('CREATE TABLE hues (t tint, num int)')
            compare("INSERT INTO hues VALUES ('a',3),('z',1),(NULL,0),('b',2),('b',5)")
            compare('CREATE INDEX hues_hash ON hues USING hash (t)')
            # The new enum value shares an ordinal and hash bucket with b.
            compare("ALTER TYPE tint ADD VALUE 'middle' AFTER 'b'")
            compare("INSERT INTO hues VALUES ('middle',7)")
            compare("INSERT INTO colors VALUES ('middle',7)")
            compare('ANALYZE colors')
            compare('ANALYZE hues')
        for setting in ['seqscan','indexscan','indexonlyscan','bitmapscan']:
            compare('SHOW enable_' + setting)
        check('* FROM probes WHERE id=1')
        compare('BEGIN')
        compare('SET LOCAL enable_seqscan=off')
        check('* FROM probes WHERE id=1')
        check('id FROM probes WHERE id=1')
        check('* FROM probes')
        check("num FROM colors WHERE t >= 'b' ORDER BY t DESC")
        check("num FROM colors WHERE t <> 'z' ORDER BY t")
        check("num FROM colors WHERE t < 'b' ORDER BY t")
        check("num FROM hues WHERE t='b' ORDER BY num")
        compare('SET LOCAL enable_indexonlyscan=off')
        check('id FROM probes WHERE id=1')
        compare('SET LOCAL enable_indexscan=off')
        check('* FROM probes WHERE id>1')
        check('* FROM probes WHERE id>1 ORDER BY id DESC')
        check('* FROM probes WHERE tag>2 ORDER BY tag')
        check("* FROM probes WHERE id>1 AND v='c'")
        check("num FROM colors WHERE t > 'z' ORDER BY t")
        check("num FROM hues WHERE t='a'")
        check("num FROM hues WHERE t='middle'")
        check("num FROM colors WHERE t > 'b' AND t <= 'middle' ORDER BY t")
        check("* FROM many WHERE id>1194 ORDER BY id DESC")
        compare('SELECT * FROM many WHERE id>=63 AND id<=205 ORDER BY id DESC')
        compare('SET LOCAL enable_bitmapscan=off')
        check('* FROM probes WHERE id=1')
        compare('ROLLBACK')
        check('* FROM probes WHERE id=1')
        compare('SET enable_seqscan=off')
        compare('SET enable_indexscan=off')
        check('* FROM probes WHERE id>1 ORDER BY id DESC')
        compare('RESET enable_seqscan')
        check('* FROM many WHERE id=713')
        compare('SET enable_bitmapscan=off')
        check('* FROM many WHERE id=713')
        compare('RESET enable_bitmapscan')
        compare('RESET ALL')
        compare('SHOW enable_seqscan')
        if native:
            assert error_code(query(client, 'SET enable_indexscan=maybe')) == '22023'
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-scan-settings-') as temp:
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
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'table plans and results matched PostgreSQL')
