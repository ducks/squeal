"""Compare synonym dictionarys with PostgreSQL."""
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
            check("CREATE TEXT SEARCH DICTIONARY nick (template=synonym,synonyms=synonym_sample)")
        check("SELECT ts_lexize('nick','Postgres'), ts_lexize('nick','indices')")
        check("BEGIN")
        check("ALTER TEXT SEARCH DICTIONARY nick (casesensitive=1)")
        check("SELECT ts_lexize('nick','Postgres'),ts_lexize('nick','postgres')")
        check("SELECT dictinitoption FROM pg_ts_dict WHERE dictname='nick'")
        check("ROLLBACK")
        check("ALTER TEXT SEARCH DICTIONARY nick (casesensitive=2)", "42601")
        check("ALTER TEXT SEARCH DICTIONARY nick (casesensitive=off)")
        check("SELECT dictinitoption FROM pg_ts_dict WHERE dictname='nick'")
        check("SELECT ts_lexize('nick','Gogle'),ts_lexize('nick','unknown')")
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
            print(layout, len(actual), 'synonym dictionary observations matched PostgreSQL')
