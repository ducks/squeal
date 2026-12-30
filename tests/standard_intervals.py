"""Compare SQL interval signs and style transitions to PostgreSQL."""
from query_comparison import compare
from storage import ROOT


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    block = sql[sql.index('-- test inputting and outputting SQL standard'):sql.index('-- test inputting ISO 8601 4.4.2.2')]
    statements = '\n'.join(line.split('--')[0] for line in block.splitlines())
    result = [s.strip() for s in statements.split(';') if s.strip()]
    for text in ['-1 02:34:56.789', '-2 days 03:00', '-1 day +2 hours 3 minutes',
                 '-1 day 2 hours -3 minutes', '-00:00:00.000001', '0.1', '25 hours',
                 '-1 month', '1 month -1 day', '1 month 03:00', '1 day', 'infinity', '-infinity']:
        result.append(f"SELECT interval '{text}', interval '{text}'::text")
    result.extend([
        "CREATE TABLE durations (a interval day to second)",
        "INSERT INTO durations VALUES ('-1 2:03:04')",
        "SELECT a, a::text FROM durations",
        "RESET IntervalStyle",
        "SELECT a, a::text FROM durations",
    ])
    return result


if __name__ == '__main__':
    compare(queries(), 'standard interval')
