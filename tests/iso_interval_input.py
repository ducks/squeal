"""Compare ISO interval forms, precision and overflow with PostgreSQL."""
from query_comparison import compare
from storage import ROOT


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    block = sql[sql.index('-- test inputting ISO 8601'):sql.index('-- overflowing with fractional fields - SQL')]
    statements = '\n'.join(line.split('--')[0] for line in block.splitlines())
    result = [s.strip() for s in statements.split(';')
              if "'P" in s or " hours'" in s or " minutes'" in s or s.strip().upper().startswith('SET ')]
    result.append('RESET IntervalStyle')
    for literal in ('1.1:0:0', '1.1:0:54.775807', '1.5:30', '2562047788.1:0:54.775807',
                    '2562047788.1:0:54.775808 ago', '1.0000000002 hours', '-2.000000015 minutes', '0.0000005 seconds',
                    '0.0000006 seconds', 'P', 'PT', 'P.5Y', 'P2.25W', 'P1.75M', 'P-1.5D', 'P2Y3Y', 'P1e-2W',
                    'PT1.75H', 'PT-1.25M', 'PT.0000005S', 'PT1.0000009S',
                    'P20231225.5T102030.75', 'P-20231225T-102030', 'PT3:02:1.5',
                    'P2--5-3', 'P2Y1', 'P1M2:00', 'PT1:2:3:4', 'PT1D', 'PT2H3',
                    'P1.5-2.5-3.5T1.5:2.5:3.5', 'P.1Y1E+2D', 'PT1e16S', 'PT1e999S',
                    'P2147483647D1D-1D', 'PT-2562047788H-54.775809S'):
        result.append(f"SELECT interval '{literal}'")
    return result


if __name__ == '__main__':
    compare(queries(), 'ISO interval')
