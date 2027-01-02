"""Compare multi-index drops and restart."""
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
            if code == '2BP01':
                diagnostic = next(e['fields'] for e in events if e['tag'] == 'E')
                records.append((diagnostic['M'], diagnostic['H']))
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields if code is None else [], rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check('CREATE TABLE "Key Set"(k int PRIMARY KEY, v int CONSTRAINT v_idx UNIQUE)')
            check('DROP INDEX "Key Set_pkey"', '2BP01')
            check("DROP INDEX v_idx", '2BP01')
            check('INSERT INTO "Key Set" VALUES (1, 2)')
            check("CREATE TABLE catalog_items(k int)")
            check("CREATE UNIQUE INDEX item_key ON catalog_items(k)")
            check("INSERT INTO catalog_items VALUES (1)")
            check("DROP INDEX CONCURRENTLY item_key, other", "0A000")
            check("DROP INDEX CONCURRENTLY item_key CASCADE", "0A000")
            check("BEGIN")
            check("DROP INDEX CONCURRENTLY item_key", "25001")
            check("ROLLBACK")
            check("INSERT INTO catalog_items VALUES (1)", "23505")
            check("DROP INDEX CONCURRENTLY item_key")
            check("DROP INDEX CONCURRENTLY item_key", "42704")
            check("DROP INDEX CONCURRENTLY IF EXISTS item_key")
            check("CREATE TABLE marks(p point)")
            for idx in ["ia","ib","ic"]:
                check("CREATE INDEX " + idx + " ON marks USING gist(p)")
            check("DROP INDEX ia, missing_idx","42704")
            check("BEGIN")
            check("DROP INDEX ia, ib, ic")
            check("ROLLBACK")
        check("SELECT count(*) FROM pg_index WHERE indrelid='marks'::regclass")
        if restart:
            check('INSERT INTO "Key Set" VALUES (1, 3)', '23505')
            check('INSERT INTO "Key Set" VALUES (2, 2)', '23505')
            check("DROP INDEX ia, ib, ic")
            check("SELECT count(*) FROM pg_index WHERE indrelid='marks'::regclass")
            check("DROP TABLE marks")
            check("CREATE TEMP TABLE tmp(p point)")
            check("CREATE INDEX ia ON tmp USING gist(p)")
            check("CREATE INDEX ib ON tmp USING gist(p)")
            check("CREATE INDEX extra ON tmp USING gist(p)")
            check("DROP INDEX CONCURRENTLY extra")
            check("DROP INDEX ia, ib")
            check("INSERT INTO catalog_items VALUES (1)")
            check("SELECT count(*) FROM catalog_items")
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
            print(layout, len(actual), 'multi-index drop observations matched PostgreSQL')
