"""Check text pattern uniqueness, inference and restart."""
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
            records.append((sql, rows(events), [(e['fields']['M'],e['fields'].get('D')) for e in events if e['tag'] == 'E' and code == '23505'], notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE mixed (label text)")
            check('CREATE UNIQUE INDEX mixed_case ON mixed(lower(label) COLLATE "C", upper(label) text_pattern_ops)')
            check("INSERT INTO mixed VALUES ('Kiwi')")
            check("CREATE TABLE stock(id int, fruit text)")
            check("CREATE UNIQUE INDEX tag_pattern ON stock(id, fruit text_pattern_ops)")
            check("CREATE UNIQUE INDEX folded_pattern ON stock(id, lower(fruit) text_pattern_ops)")
            check('CREATE UNIQUE INDEX by_collation ON stock(id, fruit COLLATE "C")')
            check('CREATE UNIQUE INDEX by_both ON stock(id, fruit COLLATE "C" text_pattern_ops)')
            check('CREATE UNIQUE INDEX folded_both ON stock(id, lower(fruit) COLLATE "C" text_pattern_ops)')
            check("CREATE UNIQUE INDEX broken_pattern ON stock(id text_pattern_ops)", "42804")
            check("INSERT INTO stock VALUES(1,'Berry'), (2,'Berry'),(1,'Berry '),(1,NULL),(1,NULL)")
        check("SELECT pg_get_indexdef('mixed_case'::regclass)")
        check("INSERT INTO mixed VALUES('kiwi')", "23505")
        prefix = "INSERT INTO mixed VALUES('KIWI') ON CONFLICT "
        check(prefix+"(upper(label)) DO NOTHING", "42P10")
        check(prefix+'(upper(label) collate "C",lower(label) text_pattern_ops) DO NOTHING', "42P10")
        check(prefix+'(upper(label) text_pattern_ops,lower(label) collate "C") DO NOTHING')
        check(prefix+"(upper(label),lower(label)) DO UPDATE SET label=excluded.label RETURNING *")
        for index in ('tag_pattern', 'folded_pattern', 'by_collation', 'by_both', 'folded_both'):
            check(f"SELECT pg_get_indexdef('{index}'::regclass)")
            check(f"SELECT pg_get_indexdef('{index}'::regclass,2,false)")
            check(f"SELECT indclass, indcollation FROM pg_index WHERE indexrelid='{index}'::regclass")
        check("INSERT INTO stock VALUES(1,'Berry')", "23505")
        check("INSERT INTO stock VALUES(1,'berry')", "23505")
        check("EXPLAIN (COSTS OFF) INSERT INTO stock VALUES(2,'Berry') ON CONFLICT (fruit,id) DO NOTHING")
        check("INSERT INTO stock VALUES(2,'Berry') ON CONFLICT (fruit,id) DO NOTHING")
        for target in ('fruit text_pattern_ops,id', 'id,fruit collate "C"',
                       'fruit collate "C" text_pattern_ops,id',
                       'fruit,id,fruit text_pattern_ops,id'):
            stmt = f"INSERT INTO stock VALUES(1,'Berry') ON CONFLICT ({target}) DO NOTHING"
            check("EXPLAIN (COSTS OFF) " + stmt)
            check(stmt)
        check("INSERT INTO stock VALUES(1,'Berry') ON CONFLICT (fruit text_pattern_ops) DO NOTHING", "42P10")
        for target in ('lower(fruit),id,lower(fruit),id', 'lower(fruit) collate "C",id',
                       'id,lower(fruit) text_pattern_ops', 'lower(fruit) collate "C" text_pattern_ops,id'):
            stmt = f"INSERT INTO stock VALUES(1,'BERRY') ON CONFLICT ({target}) DO NOTHING"
            check("EXPLAIN (COSTS OFF) " + stmt)
            check(stmt)
        check("INSERT INTO stock VALUES(1,'BERRY') ON CONFLICT (id,lower(fruit)) DO UPDATE SET fruit=excluded.fruit RETURNING fruit")
        check("INSERT INTO stock VALUES(1,'Berry') ON CONFLICT (id,lower(fruit)) DO UPDATE SET fruit=excluded.fruit RETURNING fruit")
        check("INSERT INTO stock VALUES(2,NULL) ON CONFLICT (id,lower(fruit)) DO NOTHING")
        check("INSERT INTO stock VALUES(1,'berry') ON CONFLICT (lower(fruit)) DO NOTHING","42P10")
        check("SELECT id,fruit FROM stock ORDER BY id,fruit")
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
            print(layout, len(actual), 'unique text pattern observations matched PostgreSQL')
