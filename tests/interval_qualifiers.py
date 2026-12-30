"""Compare restricted interval fields, precision, casts and result metadata."""
from query_comparison import compare
from storage import ROOT


def queries():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    sql = source.read_text()
    result = [line for line in sql.split('-- badly formatted interval')[0].splitlines()
              if line.startswith(('CREATE ', 'INSERT '))]
    start = sql.index("SELECT interval '999' second")
    block = sql[start:sql.index('-- test inputting and outputting SQL standard')]
    statements = '\n'.join(line.split('--')[0] for line in block.splitlines())
    result.extend(s.strip() for s in statements.split(';') if s.strip())
    for fields in ('year', 'month', 'day', 'hour', 'minute', 'second(1)',
                   'year to month', 'day to second(3)', 'minute to second'):
        result.append(f"SELECT NULL::interval {fields}, interval '-1.5' {fields}")
        result.append(f"SELECT interval '-2 years 3 months -4 days -12:34:56.789' {fields}")
    result.extend([
        "CREATE TABLE restricted (a interval day to minute, b interval(2), c interval year)",
        "INSERT INTO restricted VALUES ('1 2:03:04', '1.235', '3')",
        "INSERT INTO restricted VALUES (interval '23:59:59', interval '-1.235', interval '27 months')",
        "SELECT * FROM restricted ORDER BY b",
        "SELECT interval '1' day + interval '2' hour",
        "SELECT interval '1' day = interval '24' hour",
        "SELECT -interval '2' minute",
        "SELECT isfinite(interval 'infinity' year)",
    ])
    return result


if __name__ == '__main__':
    compare(queries(), 'interval qualifier')
