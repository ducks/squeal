"""Compare domain restrictions on normalized integer multirange endpoints."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in 'CMn') for e in events if e['tag'] == 'E']
            labels = [col['name'] for e in events if e['tag'] == 'T' for col in e['columns']]
            result.append((sql, rows(events), labels, errors,
                           [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
            for sql in source.read_text().splitlines()[663:667]:
                check(sql, '23514' if '-- should fail' in sql else None)
            check('CREATE DOMAIN unrestricted AS int4multirange')
            check('CREATE DOMAIN capped AS int4multirange CHECK (upper(value) < 10)')
            check('CREATE DOMAIN floored AS int4multirange CHECK (lower(value) >= -4)')
            check('CREATE DOMAIN positive AS int4multirange CHECK (lower(value) > 0)')
            check('CREATE DOMAIN small AS int4multirange CHECK (upper(value) <= 10)')
            check('CREATE TABLE probes (id int, m capped, n floored)')
            check("""INSERT INTO probes VALUES
                (1,'{[5,8],[1,2)}','{[1,3),(-5,-2)}'),
                (2,'{}','{}'), (3,'{[99,)}','{(,-100)}'),(4,NULL,NULL)""")
            check('BEGIN')
            check('CREATE DOMAIN transient AS int4multirange CHECK (lower(value) > 0)')
            check("SELECT '{[0,1)}'::transient", '23514')
            check('ROLLBACK')
            check("SELECT '{}'::transient", '42704')
        check("SELECT '{[0,1)}'::positive", '23514')
        check("SELECT '{(0,2)}'::positive")
        check("SELECT '{[5,9]}'::small")
        check("SELECT '{[5,10]}'::small", '23514')
        check("SELECT '{[1,44)}'::unrestricted")
        check("SELECT '{[1,44)}'::unrestricted::capped", '23514')
        check("SELECT '{[3,7)}'::capped::int4multirange")
        check("SELECT '{(,)}'::capped, NULL::capped, '{empty}'::capped")
        check("SELECT '{[1,9]}'::capped", '23514')
        check("SELECT '{[7,9),[1,4)}'::capped @> 8, 5 <@ '{[1,3),[7,9)}'::capped")
        check("SELECT '{[8,12),[1,3)}'::capped @> 1", '23514')
        check("SELECT '{[1,3),[-5,-2)}'::floored", '23514')
        check("SELECT '{[1,3),(-5,-2)}'::floored")
        check("SELECT int4multirange(int4range(3,10))::capped", '23514')
        check("SELECT '{[1,3),[5,6)}'::capped && '[4,9)'::int4range")
        check("SELECT lower(m),upper(m),isempty(m),m @> 3, 7 <@ m FROM probes ORDER BY id")
        check("SELECT * FROM unnest('{[9,10),[3,4)}'::floored)")
        check("INSERT INTO probes VALUES (5,'{}','{}'),(6,'{[2,99)}',NULL)", '23514')
        check("UPDATE probes SET n = '{[-5,0)}' WHERE id = 1", '23514')
        check("SELECT * FROM probes ORDER BY id")
        if restart:
            check('DROP TABLE probes')
            for name in ['capped', 'floored', 'unrestricted', 'small', 'positive']:
                check(f'DROP DOMAIN {name}')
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
            print(layout, len(actual), 'multirange domain checks matched PostgreSQL')
