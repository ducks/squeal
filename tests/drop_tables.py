"""Check DROP TABLE dependencies, atomicity and recovery against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, code, rows(events), [e.get('command') for e in events if e['tag']=='C']))

        check("CREATE TABLE root_drop (id serial PRIMARY KEY)")
        check("CREATE TABLE replica_drop (LIKE root_drop INCLUDING DEFAULTS)")
        check("CREATE TABLE spare_drop (i integer)")
        check("CREATE INDEX spare_idx ON spare_drop (i)")
        check("INSERT INTO spare_drop VALUES (9)")
        check("DROP TABLE spare_drop, absent_drop", "42P01")
        check("DROP TABLE spare_drop, root_drop", "2BP01")
        check("SELECT * FROM spare_drop")
        check("INSERT INTO replica_drop DEFAULT VALUES RETURNING id")
        check("BEGIN")
        check("DROP TABLE root_drop, public.replica_drop RESTRICT")
        check(INVENTORY)
        check("ROLLBACK")
        check(INVENTORY)
        check("DROP TABLE replica_drop, root_drop")
        check("CREATE TABLE parent_drop (a integer)")
        check("CREATE TABLE child_drop (b integer) INHERITS (parent_drop)")
        check("DROP TABLE spare_drop, parent_drop", "2BP01")
        check("DROP TABLE parent_drop, child_drop")
        check("CREATE TABLE fk_root (a integer PRIMARY KEY)")
        check("CREATE TABLE fk_ref (b integer)")
        check("ALTER TABLE fk_ref ADD CONSTRAINT fk_link FOREIGN KEY (b) REFERENCES fk_root(a)")
        check("DROP TABLE spare_drop, fk_root", "2BP01")
        check("DROP TABLE fk_root, fk_ref")
        check("DROP TABLE spare_drop, public.spare_drop")
        check("CREATE TEMP TABLE tmp_a (a int)")
        check("CREATE TEMP TABLE tmp_b (b int)")
        check("DROP TABLE tmp_a, tmp_b")
        check("CREATE TABLE retained (id int GENERATED ALWAYS AS IDENTITY)")
        check(INVENTORY)
    return results


INVENTORY = "SELECT relname, relkind FROM pg_class WHERE relnamespace=2200 ORDER BY relname"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-drop-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                actual = observe(sq.port)
            finally:
                sq.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
            try:
                with closing(Client(sq.port)) as client:
                    for sql, _, values, _ in expected[-1:]:
                        events = query(client, sql)
                        assert not error_code(events) and rows(events) == values, events
            finally:
                sq.kill()
        print(len(expected), 'DROP TABLE observations matched PostgreSQL, including recovery')
