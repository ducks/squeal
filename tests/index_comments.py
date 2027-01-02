"""Index comments follow identity and disappear on deletion."""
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
            records.append((sql, rows(events), [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42P17'], notices, [e['command'] for e in events if e['tag'] == 'C']))

        read = "SELECT obj_description('idx_comment'::regclass,'pg_class')"
        if not restart:
            check("COMMENT ON INDEX absent_ix IS 'missing'", "42P01")
            check("CREATE TABLE indexed_table (a int PRIMARY KEY, b text)")
            check("CREATE INDEX idx_comment ON indexed_table (b)")
            check("COMMENT ON INDEX indexed_table IS 'wrong'", "42809")
            check("COMMENT ON INDEX indexed_table_pkey IS 'key'")
            check("SELECT obj_description('indexed_table_pkey'::regclass,'pg_class')")
            check("COMMENT ON INDEX public.idx_comment IS 'index note'")
        check(read)
        check("BEGIN")
        check("COMMENT ON INDEX idx_comment IS ''")
        check(read)
        check("ROLLBACK")
        check(read)
        if restart:
            check("COMMENT ON INDEX idx_comment IS NULL")
            check(read)
            check("COMMENT ON INDEX idx_comment IS 'gone'")
            check("DROP INDEX idx_comment")
            check("CREATE INDEX idx_comment ON indexed_table (b)")
            check(read)
            check("DROP TABLE indexed_table")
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
            print(layout, len(actual), 'index comment observations matched PostgreSQL')
