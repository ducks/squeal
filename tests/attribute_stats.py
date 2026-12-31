"""Compare persisted attribute statistics and diagnostics against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, physical=False):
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
            if physical:
                fields = [f"{prefix}{i}" for prefix in ("stakind", "staop", "stacoll",
                                                        "stanumbers", "stavalues")
                          for i in range(1, 6)]
                check("SELECT staattnum,stainherit,stanullfrac,stawidth,stadistinct," +
                      ",".join(fields) + " FROM pg_statistic WHERE starelid = "
                      "'metrics.samples'::regclass ORDER BY staattnum,stainherit")
                return
            check("SELECT * FROM pg_stats WHERE schemaname='metrics' AND tablename='samples' "
                  "ORDER BY attname, inherited")

        def restore(target, args, inherited='false', code=None):
            check("SELECT pg_catalog.pg_restore_attribute_stats("
                  f"'schemaname','metrics','relname','samples',{target},"
                  f"'inherited',{inherited},{args}) AS restored", code)

        clear = ("SELECT pg_clear_attribute_stats(relname=>'samples',attname=>'id',"
                 "schemaname=>'metrics',inherited=>false)")
        col = "'attname','id'"
        if not restart:
            if physical:
                check("SELECT indexrelid,indkey FROM pg_index "
                      "WHERE indrelid='pg_statistic'::regclass AND indisprimary")
            check("CREATE SCHEMA metrics")
            check("CREATE TABLE metrics.samples(id int, tags text[], span int4range) "
                  "WITH (autovacuum_enabled=false)")
            check("SELECT pg_restore_attribute_stats('relname','samples')", '22023')
            for target, code in [("'attname','gone'",'42703'), ("'attnum',9::int2",'42703'),
                                 ("'attname','xmin'",'0A000'), (col+",'attnum',1::int2",'22023')]:
                restore(target, "'avg_width',5", code=code)
            restore(col, "'null_frac',0.75::real,'n_distinct',0.2::real,'avg_width',4")
            restore("'attnum',1::int2", "'correlation',0.95::real")
            restore(col, "'null_frac',0.3::real", 'true')
            inspect()
            restore(col, "'most_common_vals','{1,3}', 'most_common_freqs','{0.2,0.4}'::real[],"
                         "'histogram_bounds','{1,10,11,12}'")
            inspect()
            for bad in ["'most_common_vals','{7}'",
                        "'most_common_vals','{7}', 'most_common_freqs','{0.2,0.4}'::real[]",
                        "'most_common_vals','{7}', 'most_common_freqs','{NULL}'::real[]",
                        "'histogram_bounds','{{4,7}}'", "'histogram_bounds','{1,NULL}'",
                        "'histogram_bounds','{1,nope}'", "'bogus','x'"]:
                restore(col, "'avg_width', 6," + bad)
                inspect()
            restore("'attname','tags'", "'most_common_elems','{a,b}',"
                    "'most_common_elem_freqs','{0.1,0.2,0.1,0.2,0}'::real[],"
                    "'elem_count_histogram','{1,2,3}'::real[]")
            restore("'attname','span'", "'range_length_histogram','{1,2,Infinity}',"
                    "'range_empty_frac',0.1::real,'range_bounds_histogram','{\"[2,4)\",\"[3,9)\"}'")
            inspect()
            check("BEGIN")
            check(clear)
            inspect()
            check("ROLLBACK")
        inspect()
        if restart:
            check(clear)
            inspect()
            check("DROP TABLE metrics.samples")
            if physical:
                check("CREATE TABLE metrics.samples(id integer)")
            inspect()
    return records


def compare(physical=False):
    with tempfile.TemporaryDirectory(prefix='squeal-attributes-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False, physical) + observe(pg.port, True, physical)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart, physical))
                finally:
                    server.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
        print(len(expected), 'attribute statistics comparisons per WAL layout matched PostgreSQL')


if __name__ == '__main__':
    compare()
