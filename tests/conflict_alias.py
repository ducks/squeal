"""Compare INSERT target aliases, hidden names and EXCLUDED against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def run(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in ('C', 'M', 'P', 'H', 'D'))
                      for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), errors, events[-1]['status'],
                            [e['command'] for e in events if e['tag'] == 'C']))

        run('CREATE TABLE stock(id int PRIMARY KEY, qty int)')
        run('INSERT INTO stock AS s(qty,id) VALUES (5,1) RETURNING s.id, s.qty')
        prefix = 'INSERT INTO stock AS s VALUES(1,2) ON CONFLICT(id) DO UPDATE SET qty='
        run(prefix + 's.qty + excluded.qty RETURNING s.*')
        run(prefix + 'excluded.qty WHERE s.qty < excluded.qty RETURNING s.id')
        run(prefix + 'excluded.qty WHERE s.qty > excluded.qty RETURNING *')
        run(prefix + 'stock.qty', '42P01')
        run(prefix + 'excluded.qty WHERE stock.qty > 0', '42P01')
        run(prefix + 'qty', '42702')
        run(prefix + 'unknown_alias.qty', '42P01')
        run(prefix + 's.qty RETURNING stock.id', '42P01')
        run('INSERT INTO stock AS "Current" SELECT 2, 10 RETURNING "Current".qty')
        run('INSERT INTO stock VALUES(3,3) RETURNING stock.*')
        run('INSERT INTO stock AS s VALUES(3,5) ON CONFLICT DO NOTHING RETURNING s.*')
        batch = 'INSERT INTO stock AS s(qty,id) VALUES '
        action = ' ON CONFLICT(id) DO UPDATE SET qty=s.qty+excluded.qty RETURNING s.*'
        run(batch + '(4,1),(9,4)' + action)
        run(batch + '(2,1),(3,1)' + action, '21000')
        run(batch + '(7,5),(8)' + action, '42601')
        run(batch + '(7,5),(8,1) ON CONFLICT(id) DO NOTHING RETURNING s.id')
        run('SELECT * FROM stock ORDER BY id')
        run('BEGIN')
        run(prefix + 's.qty + 1 RETURNING s.qty')
        run('ROLLBACK')
        run('SELECT * FROM stock ORDER BY id')
        run('CREATE TABLE excluded(id int PRIMARY KEY, body text)')
        run("INSERT INTO excluded VALUES(1,'old')")
        run("INSERT INTO excluded VALUES(1,'new') ON CONFLICT(id) DO UPDATE "
            "SET body=excluded.body RETURNING *", '42P09')
        run("INSERT INTO excluded AS dst VALUES(1,'new') ON CONFLICT(id) DO UPDATE "
            "SET body=excluded.body RETURNING dst.*")
        run("INSERT INTO excluded AS dst VALUES(1,'ignore') ON CONFLICT(id) DO UPDATE "
            "SET body=dst.body RETURNING dst.*")
        run('SELECT * FROM excluded')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-conflict-alias-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'INSERT alias observations matched PostgreSQL')
