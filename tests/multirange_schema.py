"""Compare independent range and multirange schema checks with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart):
    result = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None, diagnostics=False):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            keys = 'CMDHP' if diagnostics else 'C'
            errors = [tuple(e['fields'].get(k) for k in keys) for e in events if e['tag'] == 'E']
            labels = [col['name'] for e in events if e['tag'] == 'T' for col in e['columns']]
            if errors and labels:
                print("RowDescription before error", sql, labels)
            result.append((sql, rows(events), labels if not errors else [], errors,
                           [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql'
            check((source / 'test_setup.sql').read_text().splitlines()[23])
            lines = (source / 'multirangetypes.sql').read_text().splitlines()
            for n in range(727, 739):
                check(lines[n - 1], '42501' if n == 730 else None, True)
            check('CREATE ROLE maker')
            check('CREATE SCHEMA archive')
            check('CREATE SCHEMA live')
            check('GRANT CREATE ON SCHEMA archive TO maker')
            check('SET ROLE maker')
            check('CREATE TYPE span AS RANGE (subtype=int4, multirange_type_name=archive.bands)')
            check("SELECT '{}'::archive.bands", '42501')
            check('SELECT archive.bands(span(1,3))', '42501')
            check("SELECT 'archive.bands'::regtype", '42501')
            check('SELECT public.bands(span(1,3))')
            check('CREATE TYPE segment AS RANGE (subtype=int4, multirange_type_name=live.windows)', '42501')
            check('RESET ROLE')
            check('GRANT USAGE ON SCHEMA archive TO maker')
            check('CREATE TYPE segment AS RANGE (subtype=int4, multirange_type_name=live.bands)', '42723')
            check('CREATE TYPE segment AS RANGE (subtype=int4, multirange_type_name=live.windows)')
            check('CREATE TYPE other AS RANGE (subtype=int4, multirange_type_name=live.windows)', '42710')
            check('CREATE TYPE other AS RANGE (subtype=int4, multirange_type_name=absent.bands)', '3F000')
            check('CREATE TABLE archive.bands (n integer)', '42710')
            check('CREATE TABLE examples (id int, a archive.bands, b live.windows)')
            check("INSERT INTO examples VALUES (1,public.bands(span(1,3)),'{[4,7)}')")
            check('BEGIN')
            check('ALTER SCHEMA archive RENAME TO draft')
            check("SELECT '{[4,7)}'::draft.bands")
            check('ROLLBACK')
        check('SET ROLE maker')
        check("SELECT '{[2,4)}'::archive.bands, bands(span(2,4))")
        check("SELECT '{}'::live.windows", '42501')
        check("SELECT 'archive.bands'::regtype")
        check("SELECT 'live.windows'::regtype", '42501')
        check("SELECT 'live.windows'::text::regtype", '42501')
        check('RESET ROLE')
        check("SELECT '{}'::bands", '42704')
        check("SELECT 'archive.bands'::regtype, 'live.windows'::regtype")
        check("SELECT * FROM examples ORDER BY id")
        check("SELECT a @> 2, b @> 2 FROM examples")
        check('SELECT archive.bands(span(1,3))', '42883')
        check('DROP SCHEMA archive', '2BP01', True)
        if restart:
            check('REVOKE USAGE ON SCHEMA archive FROM maker')
            check('SET ROLE maker')
            check("SELECT '{}'::archive.bands", '42501')
            check('RESET ROLE')
            check('DROP TABLE examples')
            check('DROP TYPE span')
            check('DROP TYPE segment')
            check('DROP SCHEMA archive')
            check('DROP SCHEMA live')
            check('DROP ROLE maker')
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                sq = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(sq.port, restart))
                finally:
                    sq.kill()
            bad = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not bad, bad[:6]
            print(layout, len(actual), 'multirange schema observations matched PostgreSQL')
