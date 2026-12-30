"""Cross-check relation and attribute layouts against the pinned catalogs."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from regress_module import MODULE
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def pinned():
    text = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/type_sanity.sql').read_text()
    section = text.split('**************** pg_attribute ')[1].split('**************** pg_range ')[0]
    commands = re.findall(r'^(?:SELECT|CREATE FUNCTION)\b[^;]*;', section, re.M)
    assert len(commands) == 6
    for sql in commands:
        yield sql.replace(":'regresslib'", f"'{MODULE}'")


def cases(restart):
    if not restart:
        yield from pinned()
        for oid in (3593,3597,6002,6246,0,1,1247,2662,3594,6001,6245,'NULL'):
            yield f'SELECT is_catalog_text_unique_index_oid({oid})'
        yield 'CREATE TABLE base (a integer, b text)'
        yield 'CREATE TABLE other (a integer, d bigint)'
        yield 'CREATE TABLE leaf (a integer, e bool, f text) INHERITS (base,other)'
        yield 'CREATE TABLE grand (local smallint) INHERITS (leaf)'
        yield 'ALTER TABLE base ADD COLUMN f text'
        yield 'ALTER TABLE base ADD COLUMN x int'
        yield 'CREATE TYPE mood AS ENUM (\'sad\',\'happy\')'
        yield 'CREATE TABLE kinds (x uuid, y numeric, z timestamp, a int[], b date, c timetz, d mood)'
        yield 'CREATE INDEX kinds_idx ON kinds (b,x)'
        yield 'CREATE SEQUENCE layout_seq'
        yield 'CREATE VIEW layout_view AS SELECT b, x FROM kinds'
        yield 'CREATE TYPE layout_pair AS (payload text, n int)'
    for rel in ['pg_class','pg_attribute','pg_class_oid_index','pg_stats','base','leaf','grand',
                'kinds','kinds_idx','layout_view','layout_seq','layout_pair']:
        yield f"SELECT relnatts FROM pg_class WHERE relname='{rel}'"
        yield ("SELECT attname,attnum,attinhcount,attislocal,attalign,attbyval,attstorage,attlen "
               "FROM pg_attribute a JOIN pg_class c ON a.attrelid=c.oid "
               f"WHERE c.relname='{rel}' AND a.attnum>0 ORDER BY attnum")
    yield ("SELECT c.relname, c.relnatts, t.typname FROM pg_class c "
           "JOIN pg_type t ON t.oid=c.reltype WHERE c.relname IN ('layout_pair','pg_class') ORDER BY 1")
    yield from list(pinned())[:4]


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in cases(restart):
            events = query(client, sql)
            assert not error_code(events), (sql, [e['fields'] for e in events if e['tag']=='E'])
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag']=='T' for c in e['columns']]
            results.append((sql, fields, rows(events)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-attribute-layout-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
            saved = observe(pg.port, True)
        finally:
            pg.kill()
        for restart in (False, True):
            sq = Server(base/'store', base, extra=['--regress-module',str(MODULE)])
            try:
                result = observe(sq.port, restart)
            finally:
                sq.kill()
            diff = [(a,b) for a,b in zip(saved if restart else expected, result, strict=True) if a != b]
            assert not diff, diff[:3]
        print(len(expected), 'catalog observations and', len(saved), 'restart checks matched PostgreSQL')
