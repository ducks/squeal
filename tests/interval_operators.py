"""Exercise interval comparison and negation on the pinned interval table."""
from query_comparison import compare
from storage import ROOT


def queries():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    block = path.read_text().split('-- Test edge-case overflow')[0]
    statements = '\n'.join(line.split('--')[0] for line in block.splitlines())
    result = [sql.strip() for sql in statements.split(';') if sql.strip()]
    result.extend([
        'SELECT * FROM interval_tbl_of ORDER BY f1',
        'SELECT * FROM interval_tbl_of ORDER BY f1 DESC',
        'SELECT -NULL::interval, NULL::interval < interval \'1 day\'',
        "SELECT interval '1 month' = interval '30 days'",
        "SELECT interval '-1 month' IS NOT DISTINCT FROM interval '-720 hours'",
        "SELECT interval '1 year' <> interval '365 days'",
        "SELECT interval '1 day' = '24 hours'",
        "SELECT interval 'infinity' > interval '2147483647 days'",
        "SELECT interval '-infinity' < interval '-2147483648 months'",
        "SELECT interval '1 month' > interval '29 days 23:59:59.999999'",
        "SELECT +interval '1 day'",
        "SELECT -interval '1 year -2 mons -1 day 02:00'",
    ])
    return result


if __name__ == '__main__':
    compare(queries(), 'interval operator')
