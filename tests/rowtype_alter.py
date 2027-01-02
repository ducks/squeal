"""Compare rowtype alter."""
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

        def probe():
            check(r"SELECT as_packet('(\\x4649584d45)')")
            check(r"SELECT as_text('(\\x4649584d45)')")

        if not restart:
            check("CREATE TABLE packet(payload bytea)")
            check("CREATE FUNCTION as_packet(p text) RETURNS packet IMMUTABLE LANGUAGE SQL AS $$select p::public.packet;$$")
            check("CREATE FUNCTION as_text(p packet) RETURNS text IMMUTABLE LANGUAGE SQL AS $$select p::text;$$")
            probe()
            check("BEGIN")
            check("ALTER TABLE packet ALTER COLUMN payload TYPE text")
            probe()
            check("ROLLBACK")
            probe()
            check("ALTER TABLE packet ALTER COLUMN payload TYPE text")
        probe()
        if restart:
            check("DROP FUNCTION as_packet")
            check("DROP FUNCTION as_text")
            check("DROP TABLE packet")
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
            print(layout, len(actual), 'rowtype_alter observations matched PostgreSQL')
