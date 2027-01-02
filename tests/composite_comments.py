"""Compare composite descriptions."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TYPE duo AS (a text,b integer)")
            check("COMMENT ON TYPE absent IS 'bad'", "42704")
            check("COMMENT ON COLUMN duo.missing IS 'bad'", "42703")
            check("COMMENT ON TYPE duo IS 'type_note'")
            check("COMMENT ON COLUMN duo.b IS 'field_note'")
        inspect = "SELECT classoid::int, objsubid, description FROM pg_description WHERE description IN ('type_note','field_note') ORDER BY classoid"
        check(inspect)
        if restart:
            check("COMMENT ON TYPE duo IS NULL")
            check(inspect)
            check("COMMENT ON TYPE duo IS 'type_note'")
            check("COMMENT ON COLUMN duo.b IS ''")
            check(inspect)
            check("COMMENT ON COLUMN duo.b IS 'field_note'")
            check("DROP TYPE duo CASCADE")
            check(inspect)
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
            print(layout, len(actual), 'composite comment observations matched PostgreSQL')
