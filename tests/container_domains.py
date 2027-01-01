"""Compare container domain constraints and nested INSERT assignments with PostgreSQL."""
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
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C'],
                            [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '23514']))

        read = 'SELECT * FROM parcels ORDER BY id'
        if restart:
            check(read)
            check("INSERT INTO parcels (id, item.weight) VALUES (10, 5)", '23514')
            check("INSERT INTO parcels (id, item.tags[1], item.weight) VALUES (10,'blue',8) RETURNING *")
            check("DROP TABLE parcels")
            check("DROP DOMAIN positive_sizes")
            check("DROP TYPE parcel", '2BP01')
            check("DROP TYPE parcel CASCADE")
            return results

        check("CREATE TYPE parcel AS (weight int, tags text[])")
        check("CREATE DOMAIN positive_sizes AS int[] CHECK (value[0] > 2)")
        check("CREATE DOMAIN labeled AS parcel CHECK "
              "((value).weight IS NOT NULL AND (value).tags[1] IS NOT NULL)")
        check("SELECT typname,typtype,typalign,typstorage FROM pg_type "
              "WHERE typname IN ('labeled','_labeled','positive_sizes') ORDER BY typname")
        check("CREATE TABLE parcels (id int, sizes positive_sizes, item labeled, batch labeled[])")
        check("INSERT INTO parcels (id,sizes[0],sizes[2],item.weight,item.tags[1]) "
              "VALUES (1,4,5,7,'a'), (2,3,8,1,'b') RETURNING *")
        check("INSERT INTO parcels (id,item) VALUES (3,ROW(1,'{red}')) RETURNING *")
        check("INSERT INTO parcels (id,item,batch[1].weight,batch[1].tags[1]) "
              "SELECT 4,ROW(2,'{a,b}')::labeled,3,'z' RETURNING *", '23514')
        check("INSERT INTO parcels (id,item,batch[1]) "
              "SELECT 4,ROW(2,'{a,b}')::labeled,ROW(3,'{z}')::labeled RETURNING *")
        check("INSERT INTO parcels (id,item,batch[1].weight) VALUES (5,ROW(8,'{a}'),4)", '23514')
        check("INSERT INTO parcels (id,item) VALUES (5,ROW(1,'{blue}')), (6,ROW(2,'{NULL}'))", '23514')
        check("INSERT INTO parcels (id,item,sizes[0]) SELECT 5,ROW(4,'{x}'),2", '42846')
        check("INSERT INTO parcels (id,item,sizes[0]) SELECT 5,ROW(4,'{x}')::labeled,2", '23514')
        check("INSERT INTO parcels (id) VALUES (5)", '23514')
        check("SELECT sizes[0], (item).tags[1] FROM parcels ORDER BY id")
        check("SELECT ROW(0,'{NULL}')::labeled", '23514')
        check("SELECT NULL::labeled", '23514')
        check("SELECT '{1,2}'::positive_sizes")
        check("SELECT '[0:1]={1,2}'::positive_sizes", '23514')
        check("CREATE DOMAIN pair_sizes AS integer[] CHECK "
              "(value[1] IS NOT NULL AND value[2] IS NOT NULL)")
        check("CREATE TABLE pairs (sizes pair_sizes)")
        check("INSERT INTO pairs (sizes[1]) VALUES (1)", '23514')
        check("INSERT INTO pairs (sizes[1],sizes[2]) VALUES (1,2) RETURNING *")
        check("DROP TABLE pairs")
        check("DROP DOMAIN pair_sizes")
        check(read)
    return results


def native_guards(port):
    with closing(NamedClient(port)) as client:
        for predicate, code in [("(value).missing IS NOT NULL", "42703"),
                                ("(value).weight > 3 OR (value).weight < 0", "0A000"),
                                ("(value).tags[1] > 2", "0A000")]:
            sql = f"CREATE DOMAIN rejected AS parcel CHECK ({predicate})"
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
        events = query(client, "SELECT typname FROM pg_type WHERE typname='rejected'")
        assert error_code(events) is None and rows(events) == [], events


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
                    if not restart:
                        native_guards(server.port)
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'container domain observations matched PostgreSQL')
