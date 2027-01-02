"""Compare mapped querys with PostgreSQL."""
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
            check("CREATE TEXT SEARCH DICTIONARY sp (template=ispell,dictfile=ispell_sample,afffile=ispell_sample)")
            check("CREATE TEXT SEARCH DICTIONARY syn (template=synonym,synonyms=synonym_sample)")
            check("CREATE TEXT SEARCH CONFIGURATION mapped (copy=english)")
            check("ALTER TEXT SEARCH CONFIGURATION mapped ALTER MAPPING FOR asciiword WITH sp,syn,english_stem")
        for text in ("footballklubber", "footballyklubber:b & rebookings:A & sky", "footballyklubber:b <-> sky", "indexes & indices", "booking & skies", "book <-> the <-> sky"):
            check(f"SELECT to_tsquery('mapped','{text}')")
        check("SELECT to_tsvector('mapped','footballklubber skies') @@ to_tsquery('mapped','footballklubber & sky')")
        check("SELECT to_tsvector('mapped','indices') @@ to_tsquery('mapped','indices')")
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
            print(layout, len(actual), 'mapped query observations matched PostgreSQL')
