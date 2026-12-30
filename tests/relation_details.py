"""Probe relation details against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        check("SELECT oid, amname, amtype FROM pg_catalog.pg_am ORDER BY oid")
        check("SELECT * FROM pg_am ORDER BY oid")
        check("""SELECT a.oid, a.amname, a.amhandler::oid, p.proname, p.prorettype::regtype,
                     p.pronargs, p.proargtypes[0]::regtype, p.proretset, p.provolatile
                 FROM pg_am a JOIN pg_proc p ON p.oid=a.amhandler ORDER BY a.oid""")
        assert len(results[-1][2]) == 7
        check("""SELECT oid, typname, typlen, typbyval, typtype, typinput, typoutput FROM pg_type
                 WHERE typname IN ('index_am_handler','table_am_handler') ORDER BY oid""")
        check("""SELECT 'bthandler'::regproc::oid, 'pg_catalog.ginhandler'::regproc,
                 'heap_tableam_handler(internal)'::regprocedure, '335'::regprocedure""")
        check("""SELECT attname,atttypid,attnum FROM pg_attribute
                 WHERE attrelid='pg_am'::regclass AND attnum>0 ORDER BY attnum""")
        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql'
        section = source.read_text().split(' pg_am ****************')[1].split(' pg_amop ****************')[0]
        pinned = re.findall(r'^SELECT\b[^;]*;', section, re.M)
        assert len(pinned) == 3
        for sql in pinned:
            check(sql)
        check("CREATE TABLE probe_one (i integer, mac macaddr, ts timestamp, CONSTRAINT positive CHECK (i>0))")
        details = """SELECT c.relchecks, c.relkind, c.relhasindex, c.relhasrules,
                 c.relhastriggers, c.relrowsecurity, c.relforcerowsecurity,
                 false AS relhasoids, c.relispartition, '', c.reltablespace,
                 CASE WHEN c.reloftype = 0 THEN '' ELSE c.reloftype::pg_catalog.regtype::pg_catalog.text END,
                 c.relpersistence, c.relreplident, am.amname
                 FROM pg_catalog.pg_class c
                 LEFT JOIN pg_catalog.pg_class tc ON (c.reltoastrelid = tc.oid)
                 LEFT JOIN pg_catalog.pg_am am ON (c.relam = am.oid)
                 WHERE c.oid = 'probe_one'::regclass"""
        check(details)
        check("CREATE INDEX probe_idx ON probe_one (i)")
        check(details)
        check("CREATE INDEX probe_hash ON probe_one USING hash (mac)")
        check("CREATE INDEX probe_brin ON probe_one USING brin (ts)")
        check("CREATE VIEW probe_view AS SELECT i FROM probe_one")
        check("SELECT c.relname, c.relkind, c.relhasrules, am.amname "
              "FROM pg_class c LEFT JOIN pg_am am ON c.relam = am.oid "
              "WHERE c.relnamespace = 2200 ORDER BY c.relname")
        check("CREATE TABLE parent_detail (i integer PRIMARY KEY)")
        check("CREATE TABLE child_detail (i integer)")
        check("ALTER TABLE child_detail ADD CONSTRAINT fk_probe FOREIGN KEY (i) REFERENCES parent_detail(i)")
        check("SELECT relname, relhasindex, relhastriggers FROM pg_class "
              "WHERE relnamespace = 2200 ORDER BY relname")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-relation-details-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
            with closing(NamedClient(server.port)) as client:
                # Catalog visibility alone cannot execute a handler.
                events = query(client, "SELECT bthandler(NULL)")
                assert error_code(events) in ('0A000', '42883'), events
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'relation details observations matched PostgreSQL')


if __name__ == '__main__':
    main()
