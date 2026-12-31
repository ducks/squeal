"""Compare transactional relation statistics with the pinned reference."""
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
            check("SELECT relname, relpages, reltuples, relallvisible, relallfrozen "
                  "FROM pg_class WHERE oid = 'measure.data'::regclass")

        start = "SELECT pg_catalog.pg_restore_relation_stats('schemaname','measure','relname','data',"
        clear = "SELECT pg_clear_relation_stats(relname => 'data', schemaname => 'measure')"
        if not restart:
            check("CREATE SCHEMA measure")
            check("CREATE TABLE measure.data(i int) WITH (autovacuum_enabled = false)")
            inspect()
            check(start + "'relpages', -7::int, 'reltuples', 14.5::real, "
                  "'relallvisible', 12, 'relallfrozen', 8) AS restored")
            check("CREATE INDEX by_i ON measure.data(i)")
            inspect()
            check("SELECT pg_restore_relation_stats('schemaname','measure','relname','by_i','relpages',18)")
            check("SELECT relpages FROM pg_class WHERE oid = 'measure.by_i'::regclass")
            check("BEGIN")
            check(clear)
            inspect()
            check("ROLLBACK")
            inspect()
            check("BEGIN")
            check(start + "'relpages', 23, 'bogus', 42)")
            check("SAVEPOINT s")
            check(start + "'relpages', 15, 'reltuples', 7::real)")
            inspect()
            check("ROLLBACK TO s")
            inspect()
            check("COMMIT")
            for bad in ["'NaN'::real", "'-Infinity'::real", "-2::real"]:
                check(start + f"'reltuples', {bad})")
            check(start + "'relpages', 'oops'::text, 'relallvisible', 6)")
            inspect()
            check(start + "'relpages')", 'XX000')
            check(start + "NULL, 2)", 'XX000')
            check("SELECT pg_restore_relation_stats('relname','data')", '22023')
            check("SELECT pg_restore_relation_stats('schemaname',1,'relname','data')", '22023')
            check("SELECT pg_clear_relation_stats('measure','missing')", '42P01')
            check("CREATE VIEW measure.summary AS SELECT * FROM measure.data")
            check("SELECT pg_clear_relation_stats('measure','summary')", '42809')
            check("CREATE TEMP TABLE local_stats (i int)")
            check("SELECT pg_restore_relation_stats('schemaname','pg_temp','relname','local_stats','relpages',-19)")
            check("SELECT relpages FROM pg_class WHERE oid='pg_temp.local_stats'::regclass")
            check("BEGIN")
            check("SELECT pg_clear_relation_stats('pg_temp','local_stats')")
            check("ROLLBACK")
            check("SELECT relpages FROM pg_class WHERE oid='pg_temp.local_stats'::regclass")
            check("CREATE SEQUENCE counter")
            check("SELECT pg_clear_relation_stats('public','counter')", '42809')
        inspect()
        if restart:
            check(clear)
            inspect()
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-estimates-') as tmp:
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
        print(len(expected), 'relation statistics comparisons per WAL layout matched PostgreSQL')
