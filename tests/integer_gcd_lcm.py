"""Check all int4/int8 gcd and lcm regression statements and mixed overloads."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def upstream(width):
    source = ROOT / f'.cache/reference/postgresql-18.7/src/test/regress/sql/int{width}.sql'
    statements = re.findall(r'^SELECT (?:a, b, )?(?:gcd|lcm)\([^;]*;', source.read_text(), re.M)
    assert len(statements) == 6, statements
    return statements


def observe(port):
    records = []
    with closing(NamedClient(port)) as c:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(col['name'], col['oid'], col['length'], col['modifier'])
                      for e in events if e['tag'] == 'T' for col in e['columns']]
            errors = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'E']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            # PostgreSQL may fold a failing constant before RowDescription.
            records.append((sql, fields if not code else [], rows(events), errors, params))

        def check(sql, code=None):
            record(sql, query(c, sql), code)

        for width in (4, 8):
            for sql in upstream(width):
                check(sql, None if 'VALUES' in sql else '22003')
            ty = f'int{width}'
            maximum = (1 << (8 * width - 1)) - 1
            minimum = f'({-1 - maximum})::{ty}'
            check(f'SELECT gcd({minimum}, -1::{ty}), lcm(0::{ty}, {minimum})')
            check(f'SELECT lcm({maximum}::{ty}, {maximum}::{ty})')
            check(f'SELECT gcd(NULL, {minimum}), lcm({minimum}, NULL)')
            check(f'SELECT pg_catalog.gcd(-42::{ty}, 14::int2), pg_catalog.lcm(-14, -6::{ty})')
            check(f'SELECT gcd(0::{ty}, {minimum})', '22003')
            check(f'SELECT lcm(-1::{ty}, {minimum})', '22003')
            check(f'SELECT lcm({maximum}::{ty}, 2)', '22003')
            check(f'SELECT lcm(x,2) FROM (VALUES (3::{ty}), ({maximum}::{ty})) AS v(x)', '22003')
            check(f'SELECT gcd(x,0) FROM (VALUES (3::{ty}), ({minimum})) AS v(x)', '22003')
            sql = f'SELECT gcd($1, 60::{ty}), lcm(30::{ty}, $2)'
            record(sql, c.named_parse(sql, ty))
            record('describe', c.named_describe(ty))
            for values in [(b'-18', b'12'), (None, b'0')]:
                record('bind', c.named_bind(ty, values=values))
                record('execute', c.named_execute())
                c.sync()
        check("SELECT gcd(6, 15::int8), lcm(15::int8, 6), gcd('8', 22)")
        check('SELECT gcd(NULL,NULL)', '42725')
        check('SELECT lcm(1::int2, 2::int2)', '42725')
        check('SELECT gcd(true,1)', '42883')
        check('SELECT lcm(2)', '42883')
        check("SELECT 'gcd'::regproc", '42725')
        check('SELECT 5044::regproc, 5045::regproc, 5046::regproc, 5047::regproc')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-gcd-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
            with closing(NamedClient(db.port)) as c:
                assert error_code(query(c, 'SELECT gcd(1::numeric,2)')) == '0A000'
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'gcd/lcm comparisons including all 12 pinned SQL statements matched')


if __name__ == '__main__':
    main()
