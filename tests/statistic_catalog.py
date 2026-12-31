"""Run the column import comparisons against all five pg_statistic slots."""
from attribute_stats import compare


if __name__ == '__main__':
    compare(physical=True)
