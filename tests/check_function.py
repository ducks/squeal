"""Compare CHECK function argument references in live pg_constraint catalogs."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        keys = ("SELECT conname,conkey FROM pg_constraint "
                "WHERE conrelid='items'::regclass ORDER BY conname")
        unrelated = ("SELECT conname,conkey FROM pg_constraint "
                     "WHERE conrelid='other'::regclass ORDER BY conname")
        if not restart:
            check("CREATE TABLE other(id int, CONSTRAINT positive CHECK (id>0))")
            check(unrelated)
            check("CREATE TABLE items (obsolete int, words text[], codes int[], keys text[])")
            check("ALTER TABLE items DROP obsolete")
            check("ALTER TABLE items ADD CONSTRAINT same_size CHECK (cardinality(words)=cardinality(codes))")
            check("ALTER TABLE items ADD CONSTRAINT reversed CHECK (cardinality(keys)=cardinality(words))")
            check("ALTER TABLE items ADD CONSTRAINT repeated CHECK (cardinality(keys)>0 AND cardinality(keys)<4)")
            check("INSERT INTO items VALUES ('{one,two}', '{1,2}', '{a,b}')")
            check("INSERT INTO items VALUES ('{x}', '{}', '{p}')", "23514")
            check("BEGIN")
            check("ALTER TABLE items ADD CONSTRAINT one_more CHECK (cardinality(words)>0)")
            check(keys)
            check("ROLLBACK")
        check(keys)
        check(unrelated)
        check("SELECT pg_get_constraintdef(oid),pg_get_constraintdef(oid,true) FROM pg_constraint "
              "WHERE conrelid='items'::regclass AND conname='same_size'")
        if restart:
            check("ALTER TABLE items DROP CONSTRAINT same_size")
            check(keys)
            check("DROP TABLE items,other")
    return results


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
            print(layout, len(actual), 'CHECK function observations matched PostgreSQL')
