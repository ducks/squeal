"""Compare dictionary registration, catalog options and transactional drops."""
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
            records.append((sql, rows(events), [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42P17'], notices, [e['command'] for e in events if e['tag'] == 'C']))

        prefix = "CREATE TEXT SEARCH DICTIONARY "
        if not restart:
            check(prefix + "wrong (template=unknown_template)", "42704")
            check(prefix + "gone (template=ispell,dictfile=missing,afffile=ispell_sample)", "F0000")
            check(prefix + "short_dict (template=simple)")
            check(prefix + "other_dict (template=simple,stopwords='english')")
            check(prefix + "word_dict (template=ispell,dictfile=ispell_sample,afffile=ispell_sample)")
            check(prefix + "word_dict (template=simple)", "23505")
        check("SELECT dictname,dictowner,dicttemplate,dictinitoption FROM pg_ts_dict "
              "WHERE dictnamespace=2200 ORDER BY dictname")
        check("BEGIN")
        check("DROP TEXT SEARCH DICTIONARY public.word_dict")
        check("SELECT dictname FROM pg_ts_dict WHERE dictnamespace=2200 ORDER BY dictname")
        check("ROLLBACK")
        check("SELECT dictname FROM pg_ts_dict WHERE dictnamespace=2200 ORDER BY dictname")
        if restart:
            check("DROP TEXT SEARCH DICTIONARY word_dict")
            check("DROP TEXT SEARCH DICTIONARY short_dict")
            check("DROP TEXT SEARCH DICTIONARY IF EXISTS other_dict")
            check("DROP TEXT SEARCH DICTIONARY IF EXISTS other_dict")
    return records


if __name__ == '__main__':
    for suffix in ("dict", "affix"):
        file = f"ispell_sample.{suffix}"
        assert (Path("src/server/sql/tsvector") / file).read_bytes() == (
            Path(".cache/postgresql-18.7/src/backend/tsearch/dicts") / file).read_bytes()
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
            print(layout, len(actual), 'dictionary observations matched PostgreSQL')
