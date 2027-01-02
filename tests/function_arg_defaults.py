"""Compare function arg defaults."""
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
            check("CREATE TABLE packet(payload bytea)")
            check("CREATE FUNCTION invalid(p packet default 'missing') RETURNS packet IMMUTABLE LANGUAGE SQL AS $$select p;$$", "22P02")
            check(r"CREATE FUNCTION keep_packet(p packet default '(\\x4649584d45)') RETURNS packet IMMUTABLE LANGUAGE SQL AS $$select p;$$")
            check(r"CREATE FUNCTION read_packet(p text default '(\\x4649584d45)') RETURNS packet IMMUTABLE LANGUAGE SQL AS $$select p::public.packet;$$")
            check("CREATE FUNCTION read_last(a text, b text default 'a''b') RETURNS text IMMUTABLE LANGUAGE SQL AS $$select b;$$")
        check("SELECT keep_packet()")
        check("SELECT read_packet()")
        check("SELECT read_last('first'), read_last('first','last')")
        check("SELECT pronargdefaults, pg_get_function_arguments(oid) FROM pg_proc WHERE proname = 'read_last'")
        check("ALTER TABLE packet ALTER COLUMN payload TYPE text", "0A000")
        if restart:
            check("DROP FUNCTION keep_packet")
            check("ALTER TABLE packet ALTER COLUMN payload TYPE text")
            check("SELECT read_packet()")
            check("DROP FUNCTION read_packet")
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
            print(layout, len(actual), 'function_arg_defaults observations matched PostgreSQL')
