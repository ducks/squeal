"""Compare INSERT conflict plans against PostgreSQL."""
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

        run("CREATE TABLE stock(id int PRIMARY KEY, qty int, price int)")
        run("CREATE UNIQUE INDEX by_qty ON stock(qty,price)")
        run("CREATE UNIQUE INDEX by_price ON stock(price,qty)")
        prefix = "EXPLAIN (COSTS OFF) INSERT INTO stock VALUES(1,2,3) ON CONFLICT "
        run(prefix + "DO NOTHING")
        run(prefix + "(id) DO NOTHING")
        run(prefix + "(qty,price) DO NOTHING")
        run(prefix + "(price,qty,price) DO NOTHING")
        run(prefix + "(qty) DO NOTHING", "42P10")
        run("EXPLAIN (COSTS OFF) INSERT INTO stock VALUES(1,2,3),(2,3,4) "
            "ON CONFLICT (id) DO NOTHING")
        run("SELECT * FROM stock")
        run("CREATE TABLE labels (id int primary key, item text)")
        update = ("EXPLAIN (COSTS OFF) INSERT INTO labels VALUES (1,'pear') "
                  "ON CONFLICT (id) DO UPDATE SET item=excluded.item")
        run(update)
        run(update.replace("item=excluded.item", "item=excluded.itemx"), "42703")
        run(update + " WHERE excluded.item <> 'a''b'")
        run(update + " WHERE labels.item <> 'lime'")
        run(update + " WHERE excluded.id = 2")
        run(update + " WHERE labels.item = excluded.item")
        aliased = update.replace("labels VALUES", "labels AS dst VALUES")
        run(aliased)
        run(aliased+" WHERE dst.item = excluded.item")
        run(aliased+" WHERE excluded.* IS NULL")
        run(aliased+" WHERE dst.* IS NOT NULL")
        run(aliased.replace("excluded.item", "excluded.*::text"))
        as_json = aliased.replace("COSTS OFF", "COSTS OFF, FORMAT JSON")
        run(as_json + " WHERE dst.item <> 'a\"b' RETURNING *")
        run('CREATE UNIQUE INDEX "extra""key" ON labels(id)')
        run(as_json)
        run(as_json.replace("DO UPDATE SET item=excluded.item", "DO NOTHING"))
        run(as_json.replace("item=excluded.item", "item=excluded.unknown"), "42703")
        run("SELECT * FROM labels")
        run("INSERT INTO stock VALUES(1,2,3) ON CONFLICT(id) DO NOTHING")
        run("INSERT INTO stock VALUES(2,2,3) ON CONFLICT(price,qty) DO NOTHING")
        run("SELECT * FROM stock")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-conflict-explain-') as temp:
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
        print(len(expected), 'INSERT conflict plan observations matched PostgreSQL')
