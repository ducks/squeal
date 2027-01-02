"""Compare access method and index properties, catalogs and restart."""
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
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE colors(i int, k int, payload text)")
            check("CREATE INDEX shades ON colors(i DESC NULLS LAST,k NULLS FIRST) INCLUDE (payload)")
            check("CREATE INDEX by_hash ON colors USING hash(i)")
            check("BEGIN")
            check("DROP INDEX shades")
            check("ROLLBACK")
        check("SELECT amname, pg_indexam_has_property(oid,'can_order'), "
              "pg_indexam_has_property(oid,'can_include'), pg_indexam_has_property(oid,'can_exclude'), "
              "pg_indexam_has_property(oid,'can_multi_col'), pg_indexam_has_property(oid,'unknown') "
              "FROM pg_am WHERE amtype='i' ORDER BY amname")
        check("SELECT pg_index_has_property('shades'::regclass, 'backward_scan'), "
              "pg_index_has_property('by_hash'::regclass, 'clusterable'), "
              "pg_index_has_property('colors'::regclass, 'index_scan'), "
              "pg_index_has_property(NULL,'clusterable'), pg_indexam_has_property(0,'can_order')")
        for col in range(5):
            calls = [f"pg_index_column_has_property('shades'::regclass,{col},'{key}')"
                     for key in ['desc','ASC','nulls_first','nulls_last','orderable','returnable',
                                 'distance_orderable','search_array','search_nulls','bad']]
            check("SELECT " + ", ".join(calls))
        check("CREATE TEMP TABLE shapes(b box,p polygon,c circle,r int4range)")
        for name, method in [('b','spgist'), ('p','spgist'), ('c','gist'), ('r','gist')]:
            check(f"CREATE INDEX shape_{name} ON shapes USING {method} ({name})")
            check(f"SELECT pg_index_column_has_property('shape_{name}',1,'distance_orderable'), "
                  f"pg_index_column_has_property('shape_{name}',1,'returnable')")
        check("CREATE TEMP TABLE local_values(n int)")
        check("CREATE INDEX local_desc ON local_values(n DESC)")
        check("SELECT pg_index_column_has_property('local_desc'::regclass, 1,'desc'), "
              "pg_index_column_has_property('shades'::regclass,1,'nulls_last')")
        if restart:
            check("DROP TABLE colors")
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
            print(layout, len(actual), 'index property observations matched PostgreSQL')
