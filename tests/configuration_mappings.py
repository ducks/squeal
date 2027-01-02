"""Compare configuration mappings with PostgreSQL."""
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
            results.append((sql, rows(events), [(e['fields']['C'],e['fields']['M']) for e in events if e['tag']=='N'], details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TEXT SEARCH DICTIONARY local_dict (template=simple)")
            check("CREATE TEXT SEARCH CONFIGURATION c1 (copy=english)")
            check("ALTER TEXT SEARCH CONFIGURATION c1 ALTER MAPPING FOR word,word WITH local_dict,english_stem")
            check("CREATE TEXT SEARCH CONFIGURATION c2 (copy=c1)")
            check("ALTER TEXT SEARCH CONFIGURATION c2 ALTER MAPPING REPLACE local_dict WITH simple")
        check("DROP TEXT SEARCH DICTIONARY local_dict","2BP01")
        check("BEGIN")
        check("ALTER TEXT SEARCH CONFIGURATION c2 DROP MAPPING FOR word,word")
        check("ALTER TEXT SEARCH CONFIGURATION c2 DROP MAPPING IF EXISTS FOR word,word")
        check("ALTER TEXT SEARCH CONFIGURATION c2 ADD MAPPING FOR word,word WITH simple")
        check("ROLLBACK")
        check("ALTER TEXT SEARCH CONFIGURATION c2 DROP MAPPING IF EXISTS FOR not_a_token","22023")
        check("ALTER TEXT SEARCH CONFIGURATION c2 ADD MAPPING FOR word WITH simple","23505")
        check("ALTER TEXT SEARCH CONFIGURATION c2 DROP MAPPING FOR blank","42704")
        check("SELECT m.maptokentype,m.mapseqno,m.mapdict FROM pg_ts_config_map m JOIN pg_ts_config c ON c.oid=m.mapcfg WHERE c.cfgname='c2' ORDER BY m.maptokentype,m.mapseqno")
        if restart:
            check("DROP TEXT SEARCH CONFIGURATION c1")
            check("DROP TEXT SEARCH DICTIONARY local_dict")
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
            print(layout, len(actual), 'configuration mapping observations matched PostgreSQL')
