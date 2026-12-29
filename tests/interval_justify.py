"""Check interval field normalization including PostgreSQL overflow cases."""
from query_comparison import compare
from storage import ROOT


def queries():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql'
    block = source.read_text().split('-- test justify_hours()')[1].split('-- test fractional second input')[0]
    result = ["SET intervalstyle = postgres_verbose"]
    result.extend(line for line in block.splitlines() if line.startswith("SELECT "))
    result.append("SET intervalstyle = postgres")
    for name in ['justify_hours', 'justify_days', 'justify_interval']:
        result.append(f"SELECT {name}(NULL::interval), pg_catalog.{name}('36 hours')")
        for text in [
            'infinity', '-infinity', '0', '1 month -1 microsecond',
            '-1 month 1 microsecond', '1 month -1 day 26 hours',
            '29 days 24 hours', '-30 days 1 second', '-2 days 47:59:59.999999',
            '1 day -01:00', '1 month -30 days', '2 months -60 days -24 hours',
            '1 year 365 days 1000000 hours', '-2147483648 days -25 hours',
            '2147483647 days 25 hours', '2147483647 months 31 days -1 hour',
            '9223372036854775807 us', '-9223372036854775808 us',
        ]:
            result.append(f"SELECT {name}(interval '{text}')")
    return result


if __name__ == '__main__':
    compare(queries(), 'interval normalization')
