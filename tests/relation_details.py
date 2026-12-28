"""Probe relation details against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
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
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'relation details observations matched PostgreSQL')


if __name__ == '__main__':
    main()
