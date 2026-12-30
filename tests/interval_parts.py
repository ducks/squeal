"""Compare interval fields and epoch across finite and infinite inputs."""
from query_comparison import compare
from storage import ROOT


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    result = [line for line in sql.split('-- badly formatted interval')[0].splitlines()
              if line.startswith(('CREATE ', 'INSERT '))]
    result.append('SET IntervalStyle TO postgres_verbose')
    block = sql[sql.index('-- test EXTRACT'):sql.index('CREATE TABLE INFINITE_INTERVAL_TBL')]
    statements = '\n'.join(line.split('--')[0] for line in block.splitlines())
    result.extend(s.strip() for s in statements.split(';') if s.strip())
    result.extend([
        "INSERT INTO interval_tbl VALUES ('-17 months 15 days -30:42:59.123456'), (NULL)",
        "INSERT INTO interval_tbl VALUES ('-12 months'), ('12001 months -17 days 123:01:59.999999')",
    ])
    for literal in ('-2147483648 months -2147483648 days -9223372036854775808 us',
                    '2147483647 months 2147483647 days 9223372036854775807 us'):
        result.append(f"INSERT INTO interval_tbl VALUES ('{literal}')")
    for field in ('microsecond', 'ms', 'seconds', 'minutes', 'hour', 'day', 'week', 'month',
                  'quarter', 'year', 'decade', 'century', 'millennium', 'epoch'):
        result.append(f"SELECT extract({field} FROM f1), date_part('{field}', f1) FROM interval_tbl")
    result.append("SELECT extract(day FROM interval '1' day)")
    return result


if __name__ == '__main__':
    compare(queries(), 'interval field extraction')
