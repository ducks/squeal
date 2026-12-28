"""Compare table access plans and rows before and after index maintenance."""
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
            compare('CREATE TABLE sample (id int PRIMARY KEY, tag int, v text)')
            compare('CREATE INDEX tag_idx ON sample (tag)')
            compare("INSERT INTO sample VALUES (2,4,'b'),(3,5,'x'),(1,2,'c')")
            check('* FROM sample')
            check('* FROM sample s WHERE id=1')
            check('id FROM sample WHERE id=2')
            check('* FROM sample ORDER BY id LIMIT 3')
            check('* FROM sample ORDER BY tag DESC LIMIT 2')
            check("* FROM sample s WHERE s.id=4 AND s.tag<11 AND s.v='x'")
            compare('ANALYZE sample')
            check('* FROM sample WHERE id=1')
            check('* FROM sample WHERE tag IS NOT NULL ORDER BY id DESC LIMIT 2')
            check('* FROM sample WHERE tag>=2 AND tag<10 ORDER BY tag,id')
            compare("INSERT INTO sample SELECT i, i+2, 'x' FROM generate_series(4,1200) i")
            compare('ANALYZE sample')
            check('* FROM sample WHERE tag=1')
            check('* FROM sample WHERE tag>=1200 ORDER BY tag DESC')
            check('* FROM sample WHERE id<4 ORDER BY tag DESC')
            check('id FROM sample WHERE id>=1195 ORDER BY id DESC LIMIT 3')
            check('* FROM sample WHERE id>=20 AND id<25 ORDER BY id')
            check('* FROM sample WHERE id>=10 AND tag=3 ORDER BY id DESC LIMIT 3')
            check('* FROM sample WHERE id>31 AND id<=42 AND tag=3')
            compare('BEGIN')
            compare("INSERT INTO sample VALUES (2000,5000,'new')")
            compare('SELECT * FROM sample WHERE id=2000')
            compare('SELECT * FROM sample WHERE tag=5000')
            compare('ROLLBACK')
            compare('SELECT * FROM sample WHERE id=2000')
            compare('UPDATE sample SET id=1500,tag=4000 WHERE id=1100')
            compare('SELECT * FROM sample WHERE id=1100')
            compare('DELETE FROM sample WHERE id=1110')
            compare("INSERT INTO sample VALUES (1600,NULL,'y'),(1700,4000,'dup')")
            compare('SELECT * FROM sample WHERE id>10 AND id<8')
            compare('SELECT * FROM sample WHERE tag=4000 ORDER BY id')
            if native:
                for sql in ['EXPLAIN (COSTS OFF) SELECT DISTINCT id FROM sample',
                            'EXPLAIN (COSTS OFF) SELECT * FROM sample a, sample b',
                            'EXPLAIN ANALYZE SELECT * FROM sample']:
                    assert error_code(query(client, sql)) == '0A000', sql
        compare('SELECT * FROM sample WHERE id=1500')
        compare('SELECT * FROM sample WHERE id=1110')
        compare('SELECT id FROM sample ORDER BY id DESC LIMIT 5')
        compare('SELECT * FROM sample ORDER BY tag DESC LIMIT 1')
        compare('SELECT * FROM sample WHERE tag>1100 ORDER BY tag,id')
        compare('SELECT * FROM sample WHERE tag=4000 ORDER BY id DESC')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-table-plans-') as temp:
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
