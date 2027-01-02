"""Compare Hunspell flagss with PostgreSQL."""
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
            for tag,words,affix in [('short','ispell_sample','hunspell_sample'),('long','hunspell_sample_long','hunspell_sample_long'),('numbers','hunspell_sample_num','hunspell_sample_num')]:
                check(f"CREATE TEXT SEARCH DICTIONARY d_{tag} (template=ispell,dictfile={words},afffile={affix})")
            check("CREATE TEXT SEARCH DICTIONARY d_err (template=ispell,dictfile=ispell_sample,afffile=hunspell_sample_long)","F0000")
            check("CREATE TEXT SEARCH DICTIONARY d_err (template=ispell,dictfile=ispell_sample,afffile=hunspell_sample_num)","F0000")
        for tag in ('short','long','numbers'):
            for word in ('bookings','rebooking','BOOKED','sky','sk','skies','ball','bally','unknown'):
                check(f"SELECT ts_lexize('d_{tag}','{word}')")
    return results


if __name__ == '__main__':
    for filename in ["hunspell_sample.affix","hunspell_sample_num.affix","hunspell_sample_num.dict","hunspell_sample_long.affix","hunspell_sample_long.dict"]:
        assert (Path("src/server/sql/tsvector") / filename).read_bytes() == (
            Path(".cache/postgresql-18.7/src/backend/tsearch/dicts") / filename).read_bytes()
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
            print(layout, len(actual), 'Hunspell flags observations matched PostgreSQL')
