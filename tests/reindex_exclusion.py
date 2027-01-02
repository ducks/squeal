"""Verify skipped exclusion indexes."""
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
            details = [(e['fields']['M'], e['fields'].get('D'),e['fields']['S'],e['fields']['C']) for e in events if e['tag'] in ('N','E')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE bookings (id int, slot int4range, EXCLUDE USING gist (slot WITH &&))")
            check("INSERT INTO bookings VALUES (1, '[1,2]')")
        def identity():
            return rows(query(client, "SELECT oid FROM pg_class WHERE relname='bookings_slot_excl'"))
        before = identity()
        check("REINDEX INDEX CONCURRENTLY bookings_slot_excl", "0A000")
        check("REINDEX TABLE CONCURRENTLY bookings")
        assert before and before == identity()
        check("INSERT INTO bookings VALUES (2, '[2,4]')", "23P01")
        check("SELECT * FROM bookings")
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
            print(layout, len(actual), 'exclusion index observations matched PostgreSQL')
