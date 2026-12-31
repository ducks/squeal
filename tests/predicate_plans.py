"""Verify nullable predicates and outer join plans against PostgreSQL."""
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
            compare("CREATE TABLE items (k int NOT NULL, v int, other int NOT NULL)")
            compare("CREATE TABLE second (k int, v int NOT NULL)")
            compare("CREATE TABLE missing (k int)")
            compare("INSERT INTO items VALUES (1,NULL,1),(2,3,2),(2,NULL,3)")
            compare("INSERT INTO second VALUES (2,100),(2,101),(NULL,102),(4,103)")
            compare("CREATE TABLE parent_keys (id int)")
            compare("CREATE TABLE child_keys (id int NOT NULL) INHERITS (parent_keys)")
            compare("INSERT INTO parent_keys VALUES (NULL),(1)")
            compare("INSERT INTO child_keys VALUES (2)")
        for predicate in ["a.k IS NOT NULL", "a.v IS NOT NULL", "a.k IS NULL",
                          "a.v IS NULL", "a.k IS NOT NULL OR a.v=2",
                          "a.k IS NULL OR a.other IS NULL", "a.v IS NULL OR a.other IS NULL"]:
            check("* FROM items a WHERE " + predicate)
        for condition in ["a.k IS NOT NULL", "a.k IS NULL",
                          "a.k IS NULL OR a.other IS NULL"]:
            check("* FROM items a LEFT JOIN second b ON " + condition)
        check("* FROM parent_keys WHERE id IS NULL")
        check("* FROM parent_keys WHERE id IS NOT NULL")
        compare("SELECT count(*) FROM items WHERE k IS NULL")
        compare("SELECT * FROM items a FULL OUTER JOIN second b ON a.k=b.k "
                "ORDER BY a.other,b.v")
        compare("SELECT * FROM items a FULL JOIN second b ON b.k=a.k "
                "LEFT JOIN items c ON b.v IS NULL ORDER BY a.other,b.v,c.other")
        compare("SELECT * FROM missing a FULL JOIN second b ON a.k=b.k ORDER BY b.v")
        compare("SELECT * FROM second a FULL JOIN missing b ON a.k=b.k ORDER BY a.v")
        compare("SELECT * FROM second a FULL JOIN second b ON a.k=b.k ORDER BY a.v,b.v")
        compare("SELECT * FROM items a LEFT JOIN missing b ON true "
                "LEFT JOIN second c ON b.k IS NULL ORDER BY a.other,c.v")
        compare("SELECT * FROM items a LEFT JOIN items b ON true "
                "LEFT JOIN second c ON b.k=c.k LEFT JOIN items d ON c.v IS NULL "
                "ORDER BY a.other,b.other,c.v,d.other")
        compare("SELECT * FROM items FULL JOIN second USING (k) ORDER BY items.other,second.v")
        compare("SELECT 'foo & bar'::tsquery && 'asd'")
        if native:
            assert error_code(query(client, 'SELECT * FROM items FULL JOIN second ON true')) == '0A000'
            for sql in ["SELECT 3 && 1", "SELECT 42 &< 1"]:
                assert error_code(query(client, sql)) == '42883'
            if not restart:
                assert error_code(query(client, 'CREATE TABLE copies (k int)')) is None
                assert error_code(query(client, 'INSERT INTO copies SELECT 1 FROM generate_series(1,101) x')) is None
                small = 'SELECT * FROM copies a FULL JOIN copies b ON a.k=b.k LIMIT 1 OFFSET 10200'
                sample = query(client, small)
                assert rows(sample) == [['1', '1']], sample[:3]
                assert error_code(query(client, 'INSERT INTO copies SELECT 1 FROM generate_series(1,216) x')) is None
            large = 'SELECT * FROM copies a FULL JOIN copies b ON a.k=b.k'
            assert error_code(query(client, large)) == '54000'
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-predicate-') as temp:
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
