"""Compare row-driven statistics transfers and statement rollback."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            messages = [(e['tag'], e['fields']['C'], e['fields']['M'],
                         e['fields'].get('H'), e['fields'].get('D'))
                        for e in events if e['tag'] in ('N', 'E')]
            # PostgreSQL may send a RowDescription before an execution error.
            records.append((sql, fields if code is None else None, rows(events), messages))

        def inspect():
            check("SELECT * FROM pg_stats WHERE tablename='replica' ORDER BY attname")

        if not restart:
            check("CREATE TABLE original(a integer, b text) WITH (autovacuum_enabled=false)")
            check("CREATE TABLE replica(LIKE original) WITH (autovacuum_enabled=false)")
            check("SELECT pg_restore_attribute_stats('schemaname','public','relname','original',"
                  "'attname','a','inherited',false,'avg_width',4,'null_frac',0.25::real,"
                  "'histogram_bounds','{1,2,3}')")
            check("SELECT pg_restore_attribute_stats('schemaname','public','relname','original',"
                  "'attname','b','inherited',false,'most_common_vals','{x,y}',"
                  "'most_common_freqs','{0.4,0.3}'::real[])")
            transfer = """SELECT s.attname, x.*
                FROM pg_stats s CROSS JOIN LATERAL pg_catalog.pg_restore_attribute_stats(
                   'schemaname',s.schemaname::text, 'relname','replica',
                   'attname',s.attname::text, 'inherited',s.inherited,
                   'avg_width',s.avg_width, 'null_frac',s.null_frac,
                   'most_common_vals',s.most_common_vals::text,
                   'most_common_freqs',s.most_common_freqs,
                   'histogram_bounds',s.histogram_bounds::text) AS x
                WHERE s.schemaname='public' AND s.tablename='original' """
            check("BEGIN")
            check(transfer + "AND s.attname='a'")
            inspect()
            check("ROLLBACK")
            inspect()
            check("CREATE TABLE requests (att text)")
            check("INSERT INTO requests VALUES ('a'),('not_here')")
            check("""SELECT q.att, ok.* FROM requests q CROSS JOIN LATERAL
                     pg_restore_attribute_stats('schemaname','public','relname','replica',
                     'attname', q.att, 'inherited',false,'avg_width',31) AS ok""", '42703')
            inspect()
            check(transfer + "ORDER BY s.attname")
        inspect()
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-lateral-stats-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
        print(len(expected), 'lateral statistics comparisons per WAL layout matched PostgreSQL')
