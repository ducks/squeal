"""Validate conversion DDL, catalog projection and restart against PostgreSQL."""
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
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        forward = "FOR 'LATIN1' TO 'UTF8' FROM iso8859_1_to_utf8"
        backward = "FOR 'UTF-8' TO 'LATIN1' FROM pg_catalog.utf8_to_iso8859_1"
        listing = ("SELECT conname, conforencoding, contoencoding, conproc, condefault, "
                   "connamespace = 2200, conowner = 10, oid >= 16384 "
                   "FROM pg_conversion WHERE connamespace <> 11 ORDER BY conname")
        if not restart:
            check("DROP CONVERSION demo", '42704')
            check("DROP CONVERSION IF EXISTS demo")
            check("DROP CONVERSION IF EXISTS missing.demo")
            check("CREATE CONVERSION missing.demo " + forward, '3F000')
            check("CREATE CONVERSION demo FOR 'noencoding' TO 'UTF8' FROM nope", '42704')
            check("CREATE CONVERSION demo FOR 'LATIN1' TO 'noencoding' FROM nope", '42704')
            check("CREATE CONVERSION demo FOR 'SQL_ASCII' TO 'UTF8' FROM nope", '42P17')
            check("CREATE CONVERSION demo FOR 'LATIN1' TO 'UTF8' FROM nope", '42883')
            check("CREATE CONVERSION demo FOR 'UTF8' TO 'LATIN1' FROM iso8859_1_to_utf8", 'XX000')
            check("CREATE CONVERSION demo " + forward)
            check("CREATE CONVERSION public.demo " + backward, '42710')
            check("CREATE DEFAULT CONVERSION demo_default " + forward)
            check("CREATE DEFAULT CONVERSION demo_second " + forward, '42710')
            check("CREATE SCHEMA codecs")
            check("CREATE DEFAULT CONVERSION codecs.backward " + backward)
            check(listing)
        else:
            check(listing)
            check("BEGIN")
            check("DROP CONVERSION demo")
            check(listing)
            check("ROLLBACK")
            check(listing)
            check("DROP SCHEMA codecs", '2BP01')
            check("DROP SCHEMA codecs CASCADE")
            check("DROP CONVERSION IF EXISTS public.demo")
            check("DROP CONVERSION IF EXISTS demo")
            check("DROP CONVERSION demo_default")
            check(listing)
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
            print(layout, len(actual), 'conversion observations matched PostgreSQL')
