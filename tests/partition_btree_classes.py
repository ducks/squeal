"""Compare btree partition with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P'), e['fields'].get('H')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        for strategy in ("LIST", "RANGE"):
            check(f"CREATE TABLE invalid(k point) PARTITION BY {strategy}(k)", "42704")
            check(f"CREATE TABLE invalid(k point) PARTITION BY {strategy}(k point_ops)", "42704")
            check(f"CREATE TABLE invalid(k text) PARTITION BY {strategy}(k int4_ops)", "42804")
        check("CREATE TABLE invalid(k int, CHECK (k>0) NO INHERIT) PARTITION BY RANGE(k)", "42P16")
        if not restart:
            check("CREATE TABLE ints(k int) PARTITION BY RANGE(k int4_ops)")
            check("CREATE TABLE wrong PARTITION OF ints FOR VALUES FROM (10) TO (20) PARTITION BY RANGE(bad)", "42703")
            check("CREATE TABLE small PARTITION OF ints FOR VALUES FROM (0) TO (10)")
            check("CREATE TABLE tags(k text) PARTITION BY LIST(k pg_catalog.text_ops)")
            check("CREATE TABLE tag PARTITION OF tags FOR VALUES IN ('apple')")
            check("INSERT INTO ints VALUES (8)")
            check("INSERT INTO tags VALUES ('apple')")
        check("SELECT * FROM small")
        check("SELECT * FROM tag")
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
            print(layout, len(actual), 'btree partition observations matched PostgreSQL')
