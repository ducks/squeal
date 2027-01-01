"""Configuration copies retain their original token mappings."""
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

        if not restart:
            check("CREATE TEXT SEARCH CONFIGURATION cfg_a (COPY=pg_catalog.english)")
            check("CREATE TEXT SEARCH CONFIGURATION cfg_a (COPY=simple)", "23505")
            check("CREATE TEXT SEARCH CONFIGURATION cfg_b (COPY=public.cfg_a)")
            check("DROP TEXT SEARCH CONFIGURATION cfg_a")
            check("CREATE TEXT SEARCH CONFIGURATION public.cfg_a (COPY=simple)")
            check("CREATE TEXT SEARCH CONFIGURATION missing (COPY=nowhere)", "42704")
        check("SELECT cfgname,cfgnamespace,cfgowner,cfgparser FROM pg_ts_config "
              "WHERE cfgnamespace=2200 ORDER BY cfgname")
        check("SELECT m.maptokentype,m.mapseqno,m.mapdict FROM pg_ts_config_map m "
              "JOIN pg_ts_config c ON c.oid=m.mapcfg WHERE c.cfgname='cfg_b' "
              "ORDER BY m.maptokentype,m.mapseqno")
        check("SELECT to_tsvector('cfg_a','The birds'),to_tsvector('public.cfg_b','The birds')")
        check("SELECT to_tsquery('cfg_b','dogs & cats')")
        check("BEGIN")
        check("DROP TEXT SEARCH CONFIGURATION public.cfg_b")
        check("ROLLBACK")
        check("SELECT to_tsvector('cfg_b','running')")
        if restart:
            check("DROP TEXT SEARCH CONFIGURATION cfg_a")
            check("DROP TEXT SEARCH CONFIGURATION IF EXISTS cfg_b")
            check("DROP TEXT SEARCH CONFIGURATION IF EXISTS cfg_b")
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
            print(layout, len(actual), 'configuration observations matched PostgreSQL')
