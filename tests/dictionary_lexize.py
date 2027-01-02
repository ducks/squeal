"""Compare simple dictionarys with PostgreSQL."""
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
            check("CREATE TEXT SEARCH DICTIONARY clean (template=simple,stopwords=english)")
            check("CREATE TEXT SEARCH DICTIONARY copy_words (template=simple)")
        check("SELECT ts_lexize('clean','The'),ts_lexize('clean','Cats')")
        check("SELECT ts_lexize('public.clean','BOOKS'), ts_lexize('copy_words','The')")
        check("SELECT ts_lexize('simple',''),ts_lexize('pg_catalog.english_stem','Books')")
        check("SELECT ts_lexize('clean',NULL)")
        check("BEGIN")
        check("DROP TEXT SEARCH DICTIONARY clean")
        check("SELECT ts_lexize('clean','new')","42704")
        check("ROLLBACK")
        check("SELECT ts_lexize('clean','NEW')")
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
            print(layout, len(actual), 'simple dictionary observations matched PostgreSQL')
