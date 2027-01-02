"""Compare row check casts."""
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
            check("CREATE TABLE packet(a int,b numeric)")
            check("CREATE TABLE values_in(x int,y text,CHECK ((x,y)::packet = (1,'42')::packet))")
            check(r"CREATE TABLE bytes_packet(a int,b bytea)")
            check(r"CREATE TABLE literals_in(x int,y text,CHECK(y::text = '(1,\\x4649584d45)'::bytes_packet::text))")
        check("INSERT INTO values_in VALUES (1,'42')")
        check("INSERT INTO values_in VALUES (1,'43')","23514")
        check("INSERT INTO literals_in VALUES(1,'other')","23514")
        check("ALTER TABLE packet ALTER COLUMN b TYPE bigint", "0A000")
        check("ALTER TABLE bytes_packet ALTER COLUMN b TYPE text", "0A000")
        if restart:
            check("DROP TABLE packet", "2BP01")
            check("DROP TABLE packet, values_in")
            check("DROP TABLE bytes_packet, literals_in")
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
            print(layout, len(actual), 'row_check_casts observations matched PostgreSQL')
