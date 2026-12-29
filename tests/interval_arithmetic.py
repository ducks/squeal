"""Check fractional scaling, calendar arithmetic and exceptional values."""
from query_comparison import compare
from storage import ROOT


def queries():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    sql = path.read_text()
    data = sql.split('COPY INTERVAL_MULDIV_TBL FROM STDIN;')[1].split('\\.')[0]
    result = ['CREATE TABLE interval_muldiv_tbl (span interval)']
    for value in data.strip().splitlines():
        result.append(f"INSERT INTO interval_muldiv_tbl VALUES ('{value}')")
    for op in ('* 0.3', '* 8.2', '/ 10', '/ 100', '* -0.5', '/ -0.03', '+ span', '- span'):
        result.append(f'SELECT span {op} FROM interval_muldiv_tbl')
    for literal in ('infinity', '-infinity', '0 days', '-1 month 30 days', '3 days'):
        for op in ('* 0', '* -2', '* 0.5', '/ 0', '/ -2', "* 'NaN'", "* 'Infinity'::float8",
                   "/ 'Infinity'", "+ interval '-infinity'", "- interval 'infinity'"):
            result.append(f"SELECT interval '{literal}' {op}")
    for expression in (
        "extract(epoch from '256 microseconds'::interval * (2^55)::float8)",
        "interval '3000000 months' * 1000", "interval '3000000 days' / 0.001",
        "interval '2147483647 months' + interval '1 month'",
        "interval '-2147483648 days' - interval '-2147483648 days'",
        "interval '9223372036854775807 us' + interval '1 us'",
        "interval '-9223372036854775808 us' - interval '-9223372036854775808 us'",
        "interval '1 day' + '1:23:45'", "1.5 * interval '1 month'",
        "interval '3 us' * 0.5", "interval '1 us' / 2",
        "NULL::interval * 5", "interval '5 days' / NULL::float8",
    ):
        result.append(f"SELECT {expression}")
    return result


if __name__ == '__main__':
    compare(queries(), 'interval arithmetic')
