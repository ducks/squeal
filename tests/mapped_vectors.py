"""Compare mapped vectors with PostgreSQL."""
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
            check("CREATE TEXT SEARCH DICTIONARY d1 (template=ispell,dictfile=ispell_sample,afffile=ispell_sample)")
            check("CREATE TEXT SEARCH DICTIONARY d2 (template=synonym,synonyms=synonym_sample)")
            check("CREATE TEXT SEARCH DICTIONARY d3 (template=thesaurus,dictfile=thesaurus_sample,dictionary=english_stem)")
            check("CREATE TEXT SEARCH CONFIGURATION c1 (copy=english)")
            check("ALTER TEXT SEARCH CONFIGURATION c1 ALTER MAPPING FOR asciiword WITH d2,d3,d1,english_stem")
        for text in ("one two three two", "booking the tickets", "booking skies", "supernovae stars", "footballklubber from a foot", "Postgres Gogle indices", "bookings and skies 123"):
            check(f"SELECT to_tsvector('c1','{text}')")
        check("BEGIN")
        check("ALTER TEXT SEARCH CONFIGURATION c1 DROP MAPPING FOR asciiword")
        check("SELECT to_tsvector('c1','sky 42 foot')")
        check("ROLLBACK")
        check("SELECT to_tsvector('c1','sky 42 foot')")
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
            print(layout, len(actual), 'mapped vector observations matched PostgreSQL')
