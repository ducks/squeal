"""Compare large object metadatas with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE ROLE lo_author")
            check("CREATE ROLE lo_reader")
            check("SELECT lo_from_bytea(402,'words')")
            check("ALTER LARGE OBJECT 402 OWNER TO lo_author")
            check("SET SESSION AUTHORIZATION lo_author")
            check("GRANT SELECT ON LARGE OBJECT 402 TO PUBLIC")
            check("COMMENT ON LARGE OBJECT 402 IS 'a test object'")
            check("RESET SESSION AUTHORIZATION")
        check("SELECT oid,pg_get_userbyid(lomowner),lomacl,obj_description(oid,'pg_largeobject') FROM pg_largeobject_metadata WHERE oid=402")
        check("SELECT pageno,data FROM pg_largeobject WHERE loid=402")
        check("SET SESSION AUTHORIZATION lo_reader")
        check("SELECT lo_get(402)")
        check("SELECT lo_put(402,0,'bad')","42501")
        check("RESET SESSION AUTHORIZATION")
        check("BEGIN")
        check("COMMENT ON LARGE OBJECT 402 IS NULL")
        check("SELECT obj_description(402::oid,'pg_largeobject')")
        check("ROLLBACK")
        check("DROP ROLE lo_author","2BP01")
        if restart:
            check("SELECT lo_unlink(402)")
            check("DROP ROLE lo_author")
            check("DROP ROLE lo_reader")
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
            print(layout, len(actual), 'large object metadata observations matched PostgreSQL')
