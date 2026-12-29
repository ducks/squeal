"""Compare interval extrema, sums and averages against PostgreSQL."""
from query_comparison import compare
from storage import ROOT


def queries():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    block = source.read_text().split('-- badly formatted interval')[0]
    result = [line for line in block.splitlines() if line.startswith(('CREATE ', 'INSERT '))]
    result += [
        "SELECT isfinite(f1) FROM interval_tbl",
        "SELECT isfinite(NULL::interval)",
        "SELECT min(f1), max(f1) FROM interval_tbl",
        "SELECT avg(f1) FROM interval_tbl",
        "SELECT sum(f1) FROM interval_tbl",
        "SET intervalstyle = postgres_verbose",
        "select avg(f1) from interval_tbl where isfinite(f1)",
        "SELECT sum(f1), avg(f1), min(f1), max(f1) FROM interval_tbl WHERE isfinite(f1)",
        "SELECT '4 millenniums 5 centuries 4 decades 1 year 4 months 4 days 17 minutes 31 seconds'::interval",
        "SET intervalstyle = postgres",
        "CREATE TABLE spans (k int, d interval)",
        "SELECT sum(d), avg(d), min(d), max(d) FROM spans",
        "INSERT INTO spans VALUES (1, NULL), (2, '1 month'), (2,'30 days'), (2, NULL),"
        "(3, '1 us'),(3, '2 us'),(4, '1 month'),(4, '-24 hours'),"
        "(5, 'infinity'), (5, '2 days'), (6, '-infinity'), (6, '1 day')",
        "SELECT k, sum(d), avg(d), min(d), max(d) FROM spans GROUP BY k ORDER BY k",
        "SELECT sum(d) FILTER (WHERE isfinite(d)), avg(d) FILTER (WHERE isfinite(d)) FROM spans",
    ]
    for field in ['2147483647 months', '2147483647 days', '9223372036854775807 us']:
        result.extend([
            'DELETE FROM spans',
            f"INSERT INTO spans VALUES (1,'{field}'), (1,'{field}')",
            'SELECT avg(d) FROM spans',
            'SELECT sum(d) FROM spans',
        ])
    return result


if __name__ == '__main__':
    compare(queries(), 'interval aggregate')
