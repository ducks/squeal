"""Compare manual companion naming, aggregate types and conflicting names."""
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
        def check(sql, code=None, detail=False):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = 'CMDHP' if detail else 'C'
            errors = [tuple(e['fields'].get(k) for k in fields) for e in events if e['tag'] == 'E']
            labels = [col['name'] for e in events if e['tag'] == 'T' for col in e['columns']]
            if errors and labels:
                print('RowDescription before error', sql, labels)
            result.append((sql, rows(events), labels if not errors else [], errors,
                           [e['command'] for e in events if e['tag'] == 'C']))
            return events

        if not restart:
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
            lines = path.read_text().splitlines()
            for n in [676, 677, 678, 679, 680, 681, 689, 691, 693, 695, 696, 697, 698, 700, 701]:
                code = {677: '42710', 680: '42710', 689: '42710', 695: '42883', 696: '22000'}.get(n)
                check(lines[n - 1], code, True)
                if n == 693:
                    check("SELECT typname FROM pg_type WHERE oid='textrange1[]'::regtype")
            check('BEGIN')
            check('CREATE TYPE span AS RANGE (subtype=int, multirange_type_name=bands)')
            check('SELECT bands(span(1,4))')
            check('ROLLBACK')
            check("SELECT '{}'::bands", '42704')
            check("CREATE TYPE span_multirange AS ENUM ('taken')")
            check('CREATE TYPE span AS RANGE (subtype=int, multirange_type_name=public.bands)')
            check('CREATE TYPE extra AS RANGE (subtype=int, multirange_type_name=bands)', '42710')
            check('CREATE TYPE extra AS RANGE (subtype=int, multirange_type_name=extra)', '23505', True)
            check('CREATE TYPE extra AS RANGE (subtype=int, multirange_type_name=boolean)', '42710', True)
            check('CREATE TYPE extra AS RANGE (subtype=int, multirange_type_name=int4)')
            check("SELECT '{[1,2)}'::public.int4")
            check('DROP TYPE extra')
            check('CREATE TYPE extra AS RANGE (subtype=int, multirange_type_name=foo, '
                  'multirange_type_name=bar)', '42601')
            check('CREATE TYPE f AS RANGE (subtype=float8, multirange_type_name="Real Bands")')
            check("CREATE TABLE slots (n int, m bands DEFAULT '{[1,4)}', f \"Real Bands\")")
            check("INSERT INTO slots VALUES (1,default,'{(2,4]}'),(2,bands(span(3,7)),NULL)")
            check('DROP TYPE span', '2BP01')
            check('CREATE TABLE bands(n integer)', '42710')
        check("SELECT * FROM slots ORDER BY n")
        check("SELECT public.bands(span(3,5)), 'bands'::regtype")
        check("""SELECT "Real Bands"(f(1,2)), '"Real Bands"'::regtype""")
        check("SELECT typname,typtype FROM pg_type WHERE typname IN "
              "('bands','span_multirange','f_multirange','Real Bands') ORDER BY typname")
        for ty, name in [('bands', 'span'), ('Real Bands', 'f')]:
            events = check(f'SELECT range_agg({name}(1,4))')
            oid = rows(query(client, f"SELECT oid FROM pg_type WHERE typname='{ty}'"))
            assert oid == [[str(next(e['columns'][0]['oid'] for e in events if e['tag'] == 'T'))]]
        if restart:
            check('CREATE TYPE extension_span AS RANGE (subtype=int, multirange_type_name=hstore)')
            check('CREATE EXTENSION hstore', '42710')
            check('DROP TYPE extension_span')
            check('CREATE EXTENSION hstore')
            check('CREATE TYPE extension_span AS RANGE (subtype=int, multirange_type_name=hstore)', '42710')
            check('DROP TABLE slots')
            check('DROP TYPE span')
            check('DROP TYPE f')
            check("SELECT '{}'::bands", '42704')
            check("CREATE TYPE bands AS ENUM ('ok')")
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
            print(layout, len(actual), 'multirange naming checks matched PostgreSQL')
