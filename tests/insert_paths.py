"""Compare nested INSERT assignments with the pinned PostgreSQL build."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as c:
        def check(sql, code=None, events=None):
            if events is None:
                events = query(c, sql)
            assert error_code(events) == code, (sql, events)
            commands = [e['command'] for e in events if e['tag'] == 'C']
            errors = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), commands, errors))

        read = 'SELECT * FROM parcels ORDER BY id'
        if restart:
            check(read)
            check("INSERT INTO parcels (id, batch[2].tags[1]) VALUES (20,'again') RETURNING *")
            return results
        check('CREATE TYPE parcel AS (weight int, tags text[])')
        check('CREATE TABLE parcels (id int PRIMARY KEY, sizes int[], item parcel, batch parcel[])')
        check('INSERT INTO parcels (id,sizes[3],sizes[-1]) VALUES (1,6,4),(2,NULL,8) RETURNING *')
        check('INSERT INTO parcels (id,sizes[(SELECT 0)],sizes[1+1]) SELECT 3,2,5 RETURNING *')
        check("INSERT INTO parcels (item.tags,item.weight,id) VALUES ('{a,b}',12,4) RETURNING *")
        check("INSERT INTO parcels (id,batch[2].tags[3],batch[2].weight,batch[2].tags[1],"
              "batch[0].tags[1]) VALUES (5,'a,b',7,'d','z'),(6,NULL,4,'x','y') RETURNING *")
        check('INSERT INTO parcels (id,sizes[1],sizes[1]) VALUES (7,3,6) RETURNING *')
        check('INSERT INTO parcels (id,sizes[1]) VALUES (8,DEFAULT)', '0A000')
        check('INSERT INTO parcels (id,item.weight) VALUES (8,DEFAULT)', '0A000')
        check('INSERT INTO parcels (id,sizes[NULL]) VALUES (8,2)', '22004')
        check("INSERT INTO parcels (id,item.tags[1]) VALUES (8,'ok'),(1,'duplicate')", '23505')
        check('INSERT INTO parcels (id,item.missing) VALUES (8,1)', '42703')
        check('INSERT INTO parcels (id.weight) VALUES (8)', '42804')
        check('INSERT INTO parcels (id,sizes[true]) VALUES (8,1)', '42804')
        check('INSERT INTO parcels (id,sizes,sizes[1]) VALUES (8,NULL,1)', '42701')
        check('INSERT INTO parcels (id,sizes[2]) SELECT id+10,id FROM parcels WHERE id=3 RETURNING *')
        check(read)
        sql = 'INSERT INTO parcels (id,batch[$2].tags[1]) VALUES ($1,$3) RETURNING *'
        check('parse', events=c.named_parse(sql, 'nested'))
        for number, key in [(9, -3), (10, 1)]:
            values = (str(number).encode(), str(key).encode(), b'packed')
            check('bind', events=c.named_bind('nested', values=values))
            check('execute', events=c.named_execute())
            c.sync()
        check(read)
    return results


def native_limits(port):
    with closing(NamedClient(port)) as client:
        for columns, code in [('sizes[-10000],sizes[10000]', '54000'),
                              ('sizes[1][2],sizes[3][4]', '0A000')]:
            events = query(client, f'INSERT INTO parcels (id,{columns}) VALUES (21,1,2)')
            assert error_code(events) == code, events
        events = query(client, 'SELECT id FROM parcels WHERE id=21')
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
                    if restart:
                        native_limits(server.port)
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'INSERT path observations matched PostgreSQL')
