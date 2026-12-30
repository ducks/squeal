"""Compare clock arithmetic, date shifts, interval casts and truncation."""
from query_comparison import compare


def queries():
    yield "SET TimeZone TO 'UTC'"
    for value in ["time '23:30'", "timetz '01:00+05'", "date '2024-01-31'",
                  "timestamp '2023-03-31'", "timestamptz '2024-01-31 11:15+03'",
                  "timestamp 'infinity'", "date '-infinity'"]:
        for duration in ["interval '1 month -1 day 02:00'", "interval 'infinity'",
                         "interval '-infinity'", "interval '2' hour", "NULL::interval"]:
            for op in ['+', '-']:
                yield f"SELECT {value} {op} {duration}"
            yield f"SELECT {duration} + {value}"
    for value in ['infinity', '-infinity', '-15 months -8 days -34:20:01.123456',
                  '1002 years 7 mons 5 days 10 hours 21 minutes']:
        yield f"SELECT interval '{value}'::time"
        yield f"SELECT interval '{value}'::time(2)"
        for field in ['millennium', 'century', 'decade', 'year', 'quarter', 'month', 'day',
                      'hour', 'minute', 'second', 'milliseconds', 'us', 'week', 'ago']:
            yield f"SELECT date_trunc('{field}', interval '{value}')"
    for offset in ['infinity', '-infinity', '03:30']:
        yield f"SELECT timezone(interval '{offset}', time '12:12:12')"


if __name__ == '__main__':
    compare(list(queries()), 'interval clock')
