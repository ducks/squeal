"""Compare multi-column GIN maintenance, catalogs and restart."""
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
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE tags(id int, codes int[], labels text[])")
            check("INSERT INTO tags VALUES (1,'{2,2,3}','{a,b}'),(2,'{}',NULL),(3,NULL,'{NULL,a}')")
            check("CREATE INDEX tags_pair ON tags USING gin(codes, labels)")
            check("INSERT INTO tags VALUES (4,'{3,NULL}','{a,c}'),(5,'{4}','{d,d}')")
            check("BEGIN")
            check("DELETE FROM tags WHERE id=4")
            check("ROLLBACK")
        else:
            check("UPDATE tags SET labels='{e}' WHERE id=1")
            check("DELETE FROM tags WHERE id=3")
        check("SELECT * FROM tags WHERE codes @> '{3}' ORDER BY id")
        check("SELECT * FROM tags WHERE labels && '{a}' ORDER BY id")
        check("SELECT id, '{a,a}' <@ labels, codes && '{NULL}', codes @> '{}', "
              "labels @> '{a,NULL}' FROM tags ORDER BY id")
        check("SELECT indnatts, indnkeyatts, indkey, pg_get_indexdef(indexrelid) "
              "FROM pg_index WHERE indexrelid='tags_pair'::regclass")
        if restart:
            check("DROP INDEX tags_pair")
            check("CREATE INDEX tags_labels ON tags USING gin(labels)")
            check("DROP TABLE tags")
            check("CREATE TABLE postings(i int[], j int[])")
            check("CREATE INDEX ON postings USING gin(i,j)")
            check("BEGIN")
            check("INSERT INTO postings SELECT array[1,g,g/10], array[2,g,g/10] "
                  "FROM generate_series(1,20000) g")
            check("SELECT count(*) FROM postings WHERE j @> array[50]")
            check("ROLLBACK")
            check("SELECT count(*) FROM postings")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'multi-column GIN observations matched PostgreSQL')
