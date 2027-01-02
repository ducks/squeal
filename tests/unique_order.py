"""Check unique index key ordering."""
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
            details = [(e['fields']['M'], e['fields'].get('D'),e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE parted(a int) PARTITION BY hash(a)")
            check("CREATE UNIQUE INDEX parted_idx ON parted(a)")
            check("ALTER TABLE parted ADD PRIMARY KEY USING INDEX parted_idx", "0A000")
            check("CREATE TABLE individual(a int)")
            check("CREATE UNIQUE INDEX unique_a ON individual(a) NULLS NOT DISTINCT")
            check("ALTER TABLE individual ADD PRIMARY KEY USING INDEX unique_a", "42P16")
            check("CREATE TABLE letters(k varchar(10))")
            check('CREATE UNIQUE INDEX letters_idx ON letters (k COLLATE "POSIX")')
            check("INSERT INTO letters VALUES ('A'),('a')")
            check("CREATE TABLE pairs(a int,b int)")
            check("INSERT INTO pairs VALUES (1,1),(1,2),(NULL,1),(NULL,1)")
            check("CREATE UNIQUE INDEX pair_sort ON pairs (a DESC NULLS LAST,b ASC NULLS FIRST)")
            check("CREATE UNIQUE INDEX pair_reverse ON pairs (b DESC,a)")
        check("SELECT pg_get_indexdef('letters_idx'::regclass)")
        check("SELECT indcollation FROM pg_index WHERE indexrelid='letters_idx'::regclass")
        check("ALTER TABLE letters ADD UNIQUE USING INDEX letters_idx","42809")
        check("INSERT INTO letters VALUES ('a')","23505")
        for name in ("pair_sort","pair_reverse"):
            check(f"SELECT pg_get_indexdef('{name}'::regclass)")
            check(f"SELECT indoption FROM pg_index WHERE indexrelid='{name}'::regclass")
            for prop in ("desc","nulls_first"):
                check(f"SELECT pg_index_column_has_property('{name}'::regclass,1,'{prop}')")
        check("ALTER TABLE pairs ADD UNIQUE USING INDEX pair_sort", "42809")
        check("ALTER TABLE pairs ADD PRIMARY KEY USING INDEX pair_reverse", "42809")
        check("INSERT INTO pairs VALUES (1,2)","23505")
        check("SELECT a,b FROM pairs ORDER BY a DESC,b ASC")
        check("SELECT a,b FROM pairs ORDER BY a DESC NULLS LAST,b ASC NULLS FIRST")
        check("SELECT a AS val,b FROM pairs ORDER BY val NULLS FIRST,b DESC LIMIT 3")
        check("SELECT a,b FROM pairs ORDER BY 1 DESC NULLS LAST,2 NULLS LAST")
        check("SELECT a,b FROM pairs ORDER BY 1 ASC NULLS LAST,2 DESC NULLS FIRST")
        if not restart:
            check("CREATE TABLE sparse_keys(id int, k int)")
            check("INSERT INTO sparse_keys VALUES (5,NULL),(1,3),(6,NULL),(2,-1),(7,NULL)")
            check("CREATE UNIQUE INDEX by_k ON sparse_keys(k)")
        check("SET enable_seqscan = OFF")
        check("SET enable_bitmapscan = OFF")
        for direction in ["ASC", "DESC"]:
            statement = "SELECT id,k FROM sparse_keys ORDER BY k "+direction
            check("EXPLAIN (COSTS OFF) "+statement)
            check(statement)
            check(statement+" LIMIT 2")
        check("SELECT id,k FROM sparse_keys WHERE k >= -1 ORDER BY k DESC")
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
            print(layout, len(actual), 'Unique key ordering observations matched PostgreSQL')
