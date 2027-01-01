"""Compare batch conflict handling, command counts and atomicity with PostgreSQL."""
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
        def run(sql, code=None):
            events = query(c, sql)
            assert error_code(events) == code, (sql, events)
            diagnostics = [(e['fields']['M'], e['fields'].get('H')) for e in events
                           if e['tag'] == 'E' and code == '21000']
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C'],
                            diagnostics, events[-1]['status']))

        read = 'SELECT * FROM stock ORDER BY id'
        if restart:
            run(read)
            run('INSERT INTO stock VALUES (1,12,5),(8,80,8) ON CONFLICT DO NOTHING RETURNING *')
            run(read)
            return results
        run('CREATE TABLE stock (id int PRIMARY KEY, sku int, qty int CHECK (qty >= 0))')
        run('CREATE UNIQUE INDEX stock_sku ON stock (sku)')
        insert = 'INSERT INTO stock VALUES '
        update = ' ON CONFLICT (id) DO UPDATE SET qty=excluded.qty'
        # A rejected SKU must not reserve the proposed primary key.
        run(insert + '(1,10,1),(2,10,1),(2,20,2),(1,30,3) ON CONFLICT DO NOTHING RETURNING *')
        run(insert + '(3,30,3),(1,11,7),(2,21,8)' + update + ' RETURNING *')
        run(insert + '(4,40,4),(4,41,5)' + update, '21000')
        run(insert + '(1,11,1),(1,12,2)' + update + ' RETURNING id', '21000')
        run(read)
        run(insert + '(1,11,0),(1,11,9)' + update + ' WHERE excluded.qty > 0 RETURNING qty')
        run(insert + '(4,40,4),(5,10,5) ON CONFLICT (id) DO NOTHING', '23505')
        run(insert + '(4,40,4),(5,40,5) ON CONFLICT (sku) DO NOTHING RETURNING id')
        run(insert + '(5,50,5),(6,60,-1) ON CONFLICT DO NOTHING', '23514')
        run(insert + '(1,10,1) ON CONFLICT (qty) DO NOTHING', '42P10')
        run(insert + '(1,10,1) ON CONFLICT (missing) DO NOTHING', '42703')
        run(insert + '(5,NULL,1),(6,NULL,2) ON CONFLICT (sku) DO NOTHING')
        run('BEGIN')
        run(insert + '(1,10,3),(7,70,7)' + update)
        run(read)
        run('ROLLBACK')
        run(read)
        # Changing the key must not allow a second update of the same tuple.
        run(insert + '(1,11,1),(9,90,9) ON CONFLICT (id) DO UPDATE SET id=9', '21000')
        run(insert + '(1,10,1),(1,10,2)' + update + ' WHERE false RETURNING id')
        run(read)
        run('CREATE SEQUENCE ticket')
        run("CREATE TABLE tickets (id int DEFAULT nextval('ticket'), item int unique)")
        run('INSERT INTO tickets (item) VALUES (5),(5),(6) ON CONFLICT DO NOTHING RETURNING id')
        run('INSERT INTO tickets (item) VALUES (7),(7) ON CONFLICT (item) DO UPDATE SET item=7', '21000')
        run('INSERT INTO tickets (item) VALUES (8) RETURNING id')
        run('SELECT * FROM tickets ORDER BY id')
        run('CREATE TABLE incoming (id int, sku int, qty int)')
        run('INSERT INTO incoming VALUES (3,30,2),(7,70,7)')
        run('INSERT INTO stock SELECT * FROM incoming ORDER BY id' + update)
        run(read)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-conflict-batch-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'store', base)
            try:
                actual.extend(observe(db.port, restart))
                if restart:
                    with closing(NamedClient(db.port)) as c:
                        values = ','.join(['(90,90,1)'] * 257)
                        sql = f'INSERT INTO stock VALUES {values} ON CONFLICT DO NOTHING'
                        assert error_code(query(c, sql)) == '54000'
                        assert not rows(query(c, 'SELECT id FROM stock WHERE id=90'))
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'batch conflict observations matched PostgreSQL')
