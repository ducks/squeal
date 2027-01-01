"""Compare materialized view population, COPY and recovery with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, phase):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            frames = [(e['tag'], e['body_hex']) for e in events if e['tag'] in 'CHd']
            errors = [tuple(e['fields'].get(k) for k in 'CMH') for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), frames, errors))

        def inspect(populated):
            check("SELECT relkind, relispopulated FROM pg_class WHERE relname = 'inventory'")
            check("SELECT * FROM inventory ORDER BY id", None if populated else '55000')
            check("COPY inventory(id) TO STDOUT WITH (HEADER)", None if populated else '0A000')

        if phase == 0:
            check("CREATE MATERIALIZED VIEW copytest_mv AS SELECT 1 AS id WITH NO DATA")
            check("COPY copytest_mv(id) TO stdout WITH (header)", '0A000')
            check("REFRESH MATERIALIZED VIEW copytest_mv")
            check("COPY copytest_mv(id) TO stdout WITH (header)")
            check("DROP MATERIALIZED VIEW copytest_mv")
            check("CREATE TABLE stock (id int)")
            check("CREATE MATERIALIZED VIEW inventory AS SELECT id FROM stock WITH NO DATA")
            inspect(False)
            check("INSERT INTO stock VALUES (3)")
            check("BEGIN")
            check("REFRESH MATERIALIZED VIEW inventory WITH DATA")
            inspect(True)
            check("ROLLBACK")
            inspect(False)
        elif phase == 1:
            inspect(False)
            check("REFRESH MATERIALIZED VIEW CONCURRENTLY inventory", '0A000')
            check("REFRESH MATERIALIZED VIEW inventory")
            inspect(True)
            check("REFRESH MATERIALIZED VIEW CONCURRENTLY inventory WITH NO DATA", '42601')
            check("BEGIN")
            check("REFRESH MATERIALIZED VIEW inventory WITH NO DATA")
            check("SELECT relispopulated FROM pg_class WHERE relname = 'inventory'")
            check("ROLLBACK")
            inspect(True)
            check("DELETE FROM stock")
        elif phase == 2:
            inspect(True)
            check("REFRESH MATERIALIZED VIEW inventory")
            inspect(True)
            check("REFRESH MATERIALIZED VIEW inventory WITH NO DATA")
            inspect(False)
        else:
            inspect(False)
            check("DROP MATERIALIZED VIEW inventory")
            check("CREATE MATERIALIZED VIEW inventory AS SELECT id FROM stock WITH DATA")
            inspect(True)
            check("DROP MATERIALIZED VIEW inventory")
            check("DROP TABLE stock")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-population-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = [r for phase in range(4) for r in observe(pg.port, phase)]
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for phase in range(4):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, phase))
                finally:
                    server.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
            print(layout, len(expected), 'population comparisons matched PostgreSQL')
