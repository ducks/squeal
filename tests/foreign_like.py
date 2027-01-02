"""Check foreign LIKE."""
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

        if not restart:
            check("CREATE FOREIGN DATA WRAPPER dummy")
            check("CREATE SERVER srv FOREIGN DATA WRAPPER dummy")
            check("CREATE TABLE data(a int PRIMARY KEY,b varchar COMPRESSION pglz,c int GENERATED ALWAYS AS (a * 2) STORED,d bigint GENERATED ALWAYS AS IDENTITY,e int DEFAULT 1)")
            check("CREATE STATISTICS combined ON a,b FROM data")
            check("COMMENT ON COLUMN data.b IS 'copied'")
            check("ALTER TABLE data ADD CONSTRAINT check_b CHECK (b = 'text')")
            check("CREATE FOREIGN TABLE copied(LIKE data INCLUDING ALL) SERVER srv")
            check("CREATE FOREIGN TABLE plain(LIKE data EXCLUDING ALL) SERVER srv")
            check("DROP TABLE data")
        for table in ["copied","plain"]:
            check(f"SELECT attname,attnotnull,atthasdef,attgenerated,attidentity,attcompression FROM pg_attribute WHERE attrelid='{table}'::regclass AND attnum>0 ORDER BY attnum")
            check(f"SELECT conname,contype FROM pg_constraint WHERE conrelid='{table}'::regclass ORDER BY conname")
            check(f"SELECT stxname,stxkeys FROM pg_statistic_ext WHERE stxrelid='{table}'::regclass")
            check(f"SELECT * FROM {table}", "55000")
        if restart:
            check("DROP FOREIGN TABLE copied")
            check("DROP FOREIGN TABLE plain")
            check("DROP SERVER srv")
            check("DROP FOREIGN DATA WRAPPER dummy")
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
            print(layout, len(actual), 'foreign LIKE observations matched PostgreSQL')
