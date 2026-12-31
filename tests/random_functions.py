"""Compare independent seeded connections, interleaved distributions and rollback."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as first, closing(NamedClient(port)) as second:
        def check(sql, connection=first, code=None):
            events = query(connection, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))
            return rows(events)

        for c in (first, second):
            check("SELECT setseed(-0.375)", c)
        sample = "SELECT random(), random(3, 18), random(-0.003, 0.4) FROM generate_series(1, 11)"
        first_draws = check(sample)
        check("BEGIN")
        check(sample)
        check("ROLLBACK")
        check("SELECT random(NULL::integer, 2), setseed(NULL), random_normal(NULL)")
        check(sample)
        assert check(sample, second) == first_draws
        check("SET extra_float_digits = -1")
        check("SELECT random_normal(),random_normal(5),random_normal(stddev=>0.2,mean=>-4)")
        check("SELECT random(max=>20000000000, min=>3), random(-1::int2, 10)")
        check("SELECT random(-10000000000000000000000000.03,4.3),random(4.00,4.0)")
        check("SELECT random(-1::int2, 10::int2)", code='42725')
        check("SELECT random(NULL,NULL)", code='42725')
        check("SELECT random(1,2::float8)", code='42883')
        check("SELECT random(12,11)", code='22023')
        check("SELECT random('NaN'::numeric,1)", code='22023')
        check("SELECT setseed(-2)", code='22023')
        check("SELECT random(), pg_catalog.random()")
        check("SELECT setseed(0)")
        for events in [first.named_parse('SELECT random($1::int,$2::int)', 'bounds'),
                       first.named_bind('bounds', values=[b'-8', b'12'])]:
            assert error_code(events) is None, events
        outcome = first.named_execute()
        assert error_code(outcome) is None and len(rows(outcome)) == 1, outcome
        results.append(('extended', rows(outcome)))
        first.send('S')
        first.read_until({'Z'})
        check("SELECT random()")
    return results


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        native = Server(base / 'native', base)
        try:
            actual = observe(native.port)
        finally:
            native.kill()
        for a, b in zip(expected,actual,strict=True):
            assert a == b, (a, b)
        print(len(actual), 'session random observations matched PostgreSQL')


if __name__ == '__main__':
    main()
