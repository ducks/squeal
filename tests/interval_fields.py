"""Compare interval input fields, positions, table values and soft errors."""
from query_comparison import compare
from storage import ROOT


def input_queries():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    block = path.read_text().split('-- test interval operators')[0]
    queries = [s for s in block.splitlines() if s.startswith(('SET ', 'SELECT ', 'INSERT ', 'CREATE '))]
    queries.append("SELECT * FROM interval_tbl")
    for literal in (
        '0-11', '-0-11', '1-2', '+1-3 -2 +00:01:02', '-1-3 +2 -00:01',
        '1-12', '0-23', '2.5 years', '-0.125 year', '0.375 year', '1.2 months',
        '1.25 months', '-1.25 months', 'P1.5M', 'P1.5Y', '1.5 decades',
        '0.5 century', '1 millennium', '@ 0', '@ 1 mon 2 days -04:03:02 ago',
        '@ 2 DAYS AGO', '2 03:04', '2.5 01:00', '-1 +23:59:59.123456',
        '500 seconds 99 milliseconds 51 microseconds', '5.5 seconds 3 milliseconds',
        '1:20:05 5 microseconds', '1 second 2 seconds', '1 day 1 day',
        '1-2 3 months', '1 day 2 03:00', '2 days ago ago', 'ago', '@', '',
        '  INVALID DAY ', '2147483648 days', '-2147483649 days', '2147483647 years',
        '178956971 years', '9223372036854775808 us', '1:61', '1:02:62',
    ):
        queries.append(f"SELECT interval '{literal}'")
    return queries


if __name__ == '__main__':
    compare(input_queries(), 'interval field')
