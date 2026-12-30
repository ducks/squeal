"""Compare PostgreSQL numeric interval construction and argument ordering."""
from query_comparison import compare
from storage import ROOT


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    result = ['SET IntervalStyle TO postgres_verbose']
    result.extend(line for line in sql.splitlines() if line.startswith('select make_interval('))
    result.extend([
        'RESET IntervalStyle',
        "SELECT parse_ident('a.b[]', strict => false), make_interval(mins := 1, days => 2)",
        'SELECT make_interval()',
        'SELECT make_interval(1,2,3,4,5,6,7.25)',
        'SELECT make_interval(2, days => -5, months := 1)',
        'SELECT make_interval(secs => NULL)',
        'SELECT make_interval(NULL, mins => 5)',
        'SELECT make_interval(secs => 0.0000015)',
        'SELECT make_interval(secs => -0.0000005)',
        'SELECT make_interval(days := 1, days := 2)',
        'SELECT make_interval(days := 1, 2)',
        'SELECT make_interval(1, years => 2)',
        "SELECT make_interval(missing => 2)",
        "SELECT make_interval(1,2,3,4,5,6,7,8)",
        'SELECT make_interval(days => i) FROM generate_series(1,3) AS s(i)',
    ])
    return result


if __name__ == '__main__':
    compare(queries(), 'make_interval')
