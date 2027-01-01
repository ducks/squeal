"""Pinned catalog FK rows, local variables, EXECUTE, and real violations."""
from contextlib import closing
from pathlib import Path
import tempfile

from catalog_fk_metadata import extract, MODULE
from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[-4:])
            columns = [(f['name'], f['oid']) for e in events if e['tag'] == 'T' for f in e['columns']]
            messages = [(e['fields']['S'], e['fields']['M']) for e in events if e['tag'] == 'N']
            return columns, rows(events), messages
        metadata = check('SELECT * FROM pg_catalog.pg_get_catalog_foreign_keys()')
        assert len(metadata[1]) == 219
        yield metadata
        yield check('SELECT k.fkcols[1], k.pkcols, k.is_opt '
                    'FROM pg_get_catalog_foreign_keys() AS k WHERE k.is_array')
        yield check("""SELECT quote_ident('field'), quote_ident('Upper "X"'), quote_ident('select'),
                            quote_ident(NULL)""")
        yield check("SELECT ctid IS NOT NULL AS physical FROM pg_proc WHERE oid=1242")
        yield check("CREATE TABLE claimed (a int, b int)")
        yield check("CREATE TABLE actual (id int)")
        yield check("INSERT INTO claimed VALUES (4, 0), (3, 1)")
        yield check("INSERT INTO actual VALUES (3), (4)")
        yield check("""DO $body$
            DECLARE d record; item record; keyname text; command text; n int;
            BEGIN
                FOR d IN SELECT ARRAY['a','b'] AS attrs LOOP
                    n := array_length(d.attrs, 1);
                    FOR j IN 1..n LOOP
                        keyname := quote_ident(d.attrs[j]);
                        command := 'SELECT ' || keyname || ' FROM claimed c WHERE NOT EXISTS '
                            || '(SELECT 1 FROM actual p WHERE p.id = c.' || keyname || ') ORDER BY 1';
                        IF j > 1 THEN RAISE NOTICE '%% % = %', j, keyname;
                        ELSE RAISE NOTICE 'first'; END IF;
                        FOR item IN EXECUTE command LOOP
                            RAISE WARNING 'missing % for %', item, keyname;
                        END LOOP;
                    END LOOP;
                END LOOP;
            END $body$""")
        yield check("""DO $$ DECLARE r record; BEGIN
            FOR r IN EXECUTE 'SELECT 2 AS n' LOOP
              RAISE NOTICE '%', r.n;
            END LOOP;
        END $$""")
        yield check("SET client_min_messages=warning")
        yield check("DO $$ DECLARE r record; BEGIN FOR r IN SELECT 1 AS v LOOP "
                    "RAISE NOTICE 'skip'; RAISE WARNING '%',r.v; END LOOP; END $$")
        yield check("RESET client_min_messages")
        yield check("DO $$ DECLARE r record; BEGIN FOR r IN EXECUTE NULL LOOP "
                    "RAISE WARNING 'unexpected'; END LOOP; END $$", '22004')


if __name__ == '__main__':
    assert MODULE.read_text() == extract()
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = list(observe(pg.port))
        finally:
            pg.kill()
        sq = Server(base / 'sq', base)
        try:
            actual = list(observe(sq.port))
        finally:
            sq.kill()
        for i, (left, right) in enumerate(zip(expected, actual, strict=True)):
            assert left == right, (i, left, right)
        print(len(actual), 'catalog and record loop observations matched PostgreSQL')
