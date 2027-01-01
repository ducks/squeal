"""Compare scalar subqueries in INSERT VALUES with the pinned PostgreSQL build."""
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

        read = 'SELECT * FROM shipments ORDER BY id'
        if restart:
            check(read)
            check('INSERT INTO shipments VALUES (90,(SELECT max(qty) FROM shipments)) RETURNING *')
            sql = 'INSERT INTO shipments VALUES (91,(SELECT qty FROM stock))'
            check('parse retyped', events=c.named_parse(sql, 'typed'))
            c.sync()
            check('DROP TABLE stock')
            check('CREATE TABLE stock (qty text)')
            check('bind retyped', '42804', events=c.named_bind('typed'))
            c.sync()
            check('SELECT id FROM shipments WHERE id=91')
            return results

        check('CREATE TABLE stock (sku int, qty int)')
        check('INSERT INTO stock VALUES (1,10),(2,20)')
        check("CREATE TABLE shipments (id int PRIMARY KEY, qty int, label text DEFAULT 'boxed')")
        check("INSERT INTO shipments VALUES (1,9,DEFAULT),"
              "((SELECT 2),(SELECT units FROM (VALUES (4)) AS line(units)), 'open') RETURNING *")
        check('INSERT INTO shipments VALUES (3,(SELECT qty FROM stock WHERE sku=9)) RETURNING *')
        check('INSERT INTO shipments VALUES (4,1+(SELECT qty FROM stock WHERE sku=2)) RETURNING *')
        check('INSERT INTO shipments VALUES (5,8),(6,(SELECT qty FROM stock)) RETURNING *', '21000')
        check('INSERT INTO shipments VALUES (7,(SELECT sku,qty FROM stock))', '42601')
        check(read)
        check('INSERT INTO shipments VALUES (8,80),(9,(SELECT qty FROM shipments WHERE id=8)) '
              'ON CONFLICT DO NOTHING RETURNING *')
        check('CREATE TEMP TABLE local_items (n int)')
        check('INSERT INTO local_items VALUES (5)')
        check('INSERT INTO local_items VALUES ((SELECT max(n) FROM local_items)) RETURNING *')
        check('CREATE SCHEMA warehouse')
        check('CREATE TABLE warehouse.stock (qty int)')
        check('INSERT INTO warehouse.stock VALUES (33)')
        check('INSERT INTO shipments VALUES (14,(SELECT qty FROM warehouse.stock)) RETURNING *')
        check('INSERT INTO shipments VALUES (15,coalesce(7,(SELECT qty FROM stock))) RETURNING *')
        check('BEGIN')
        check('INSERT INTO stock VALUES (3,30)')
        check('INSERT INTO shipments VALUES (10,(SELECT qty FROM stock WHERE sku=3)) RETURNING *')
        check('ROLLBACK')
        check(read)
        sql = 'INSERT INTO shipments VALUES ($1,(SELECT qty FROM stock WHERE sku=$2)) RETURNING *'
        check('parse', events=c.named_parse(sql, 'ship'))
        for number, key in [(11, 1), (12, 1), (13, 3)]:
            if number == 12:
                check('UPDATE stock SET qty=15 WHERE sku=1')
            check('bind', events=c.named_bind('ship', values=(str(number).encode(), str(key).encode())))
            check('execute', events=c.named_execute())
            c.sync()
        check(read)
    return results


def native_guards(port):
    with closing(NamedClient(port)) as c:
        def run(sql, code=None):
            events = query(c, sql)
            assert error_code(events) == code, (sql, events)
            return rows(events)

        run('CREATE ROLE loader')
        run('CREATE TEMP TABLE hidden (qty int)')
        run('INSERT INTO hidden VALUES (10)')
        run('SET ROLE loader')
        run('CREATE TEMP TABLE staging (qty int)')
        run('INSERT INTO staging VALUES ((SELECT qty FROM hidden))', '0A000')
        assert run('SELECT * FROM staging') == []
        run('RESET ROLE')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-insert-subquery-') as temp:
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
                    native_guards(db.port)
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'INSERT subquery observations matched PostgreSQL')
