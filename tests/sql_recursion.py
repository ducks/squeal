"""Compare bounded recursive SQL function calls with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restored=False, native=False):
    records = []
    with closing(NamedClient(port)) as c:
        def check(sql, code=None):
            events = query(c, sql)
            assert error_code(events) == code, (sql, events)
            message = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '54001']
            if code == '54001':
                assert message == ['stack depth limit exceeded'], events
            records.append((sql, rows(events), code, message, events[-1]['status'],
                            [e['command'] for e in events if e['tag'] == 'C']))

        if not restored:
            check("CREATE FUNCTION bounce() RETURNS int AS 'SELECT bounce()' LANGUAGE SQL")
            check("""CREATE FUNCTION walk(n int) RETURNS int STRICT LANGUAGE SQL AS $$
                 SELECT CASE WHEN n >= 3 THEN n ELSE walk(n+1) END $$""")
            check("CREATE FUNCTION first_step() RETURNS int LANGUAGE SQL AS 'SELECT 41'")
            check("CREATE FUNCTION back_step() RETURNS int LANGUAGE SQL AS 'SELECT first_step()+1'")
            check("SELECT back_step()")
            check("BEGIN")
            check("CREATE OR REPLACE FUNCTION first_step() RETURNS int LANGUAGE SQL AS 'SELECT back_step()'")
            check("SELECT back_step()", '54001')
            check("SELECT 7", '25P02')
            check("ROLLBACK")
            check("SELECT back_step()")
            check("CREATE FUNCTION forever(int) RETURNS int STRICT LANGUAGE SQL AS 'SELECT 1+forever($1)'")
        check("SELECT walk(1), walk(2), walk(3), walk(4), walk(NULL)")
        check("SELECT bounce()", '54001')
        check("SELECT 1 + bounce()", '54001')
        check("SELECT 1")
        check("SELECT forever(NULL)")
        check("SELECT forever(7)", '54001')
        check("SELECT back_step()")
        check("SELECT 'version'::regproc::oid")
        if native:
            result = rows(query(c, "SELECT version(),pg_catalog.version()"))
            assert result[0][0] == result[0][1] and result[0][0].startswith(
                'Squeal ' + (ROOT / 'VERSION').read_text().strip() + ' on '), result
            assert error_code(query(c, 'DROP FUNCTION first_step()')) == '2BP01'
            assert rows(query(c, 'SELECT back_step()')) == [['42']]
            if not restored:
                assert error_code(query(c, 'CREATE FUNCTION leaf() RETURNS int RETURN NULL::int')) is None
                for name, child in [('many', 'leaf'), ('wide', 'many')]:
                    args = ','.join([f'{child}()'] * 65)
                    sql = f'CREATE FUNCTION {name}() RETURNS int RETURN coalesce({args})'
                    assert error_code(query(c, sql)) is None, sql
                assert error_code(query(c, 'SELECT wide()')) == '54000'
                assert rows(query(c, 'SELECT many()')) == [[None]]
    return records


def main():
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restored=True)
        finally:
            pg.kill()
        actual = []
        for restored in [False, True]:
            sq = Server(base / 'squeal', base)
            try:
                actual.extend(observe(sq.port, restored, native=True))
            finally:
                sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'recursive call observations matched PostgreSQL')


if __name__ == '__main__':
    main()
