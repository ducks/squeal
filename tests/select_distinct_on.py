"""Verify DISTINCT ON execution and sort plans against PostgreSQL."""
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
            compare("CREATE TABLE events (k int, id int, label text)")
            compare("INSERT INTO events VALUES (1,1,'a'),(2,2,'b'),(1,3,'c'),"
                    "(2,1,NULL),(NULL,5,'z'),(NULL,9,'a')")
            compare("CREATE TABLE lattice (u int, v int, w int)")
            compare("INSERT INTO lattice SELECT i%10,i%10,i%10 FROM generate_series(1,1000) AS i")
            compare("CREATE INDEX lattice_uv ON lattice (u,v)")
            compare("ANALYZE lattice")
        for body in ["(k) k,id,label FROM events ORDER BY k,id DESC",
                     "(k) label FROM events ORDER BY k DESC,id",
                     "(1) k,id FROM events ORDER BY 1 USING <,2 USING >",
                     "(bucket) k AS bucket,label FROM events ORDER BY bucket,id",
                     "(id,k) id,k FROM events ORDER BY k,id",
                     "(k,k) k,label FROM events ORDER BY k,id LIMIT 1 OFFSET 1",
                     "(floor(random())) floor(random()),id FROM events ORDER BY 1,id",
                     "(k) k,id FROM events WHERE k=2 ORDER BY k,id",
                     "(k) k,id FROM events WHERE k=99 ORDER BY k",
                     "(k) k,id FROM events WHERE false",
                     "(k) k,id FROM events ORDER BY k,label DESC"]:
            compare("SELECT DISTINCT ON " + body)
        for body in ["(k,id) k,id FROM events ORDER BY k,label,id",
                     "(id) k,id FROM events ORDER BY k"]:
            sql="SELECT DISTINCT ON " + body
            events=query(client,sql)
            assert error_code(events)=="42P10", (sql,events)
            results.append((sql,[(e['fields']['M'],e['fields']['P'])
                                 for e in events if e['tag']=='E']))
        check("DISTINCT ON (k) k,id FROM events WHERE k=1 ORDER BY 1")
        check("DISTINCT ON (k) k,id FROM events WHERE k=1 ORDER BY 1,2")
        compare("SHOW enable_hashagg")
        compare("SET enable_hashagg TO OFF")
        compare("SHOW enable_hashagg")
        check("DISTINCT ON (v,u) u,v FROM lattice")
        check("DISTINCT ON (v,u) u,v FROM lattice ORDER BY v")
        check("DISTINCT ON (v,u) u,v FROM (SELECT * FROM lattice ORDER BY u) s")
        check("DISTINCT ON (v,u) u,v FROM (SELECT * FROM lattice ORDER BY u,w,v) s ORDER BY v,u,w")
        compare("RESET enable_hashagg")
        compare("SHOW enable_hashagg")
        compare("BEGIN")
        compare("INSERT INTO lattice VALUES (NULL,NULL,0),(-3,20,1),(4,-3,0)")
        compare("SELECT DISTINCT ON (v,u) u,v FROM lattice ORDER BY u,v")
        compare("ROLLBACK")
        compare("SELECT DISTINCT ON (v,u) u,v FROM lattice ORDER BY u,v")
        if native:
            assert error_code(query(client, 'SET enable_hashagg=maybe')) == '22023'
            assert error_code(query(client, 'SELECT DISTINCT ON (k) k,count(*) FROM events GROUP BY k')) == '0A000'
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-distinct-on-') as temp:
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
