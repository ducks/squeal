# Boolean aggregates

`bool_and` and `every` return true when all contributing values are true.
Both skip NULL values and return NULL when no values contribute. The two
names share the same aggregation logic and retain their own result labels.
FILTER runs before the argument expression. A false value fixes the result
but later contributing expressions still run and can report errors.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/boolean_aggregates.py && python3 tests/aggregate_filter.py && python3 tests/number_format.py'
```

Squeal matched PostgreSQL 18.7 on 101 boolean aggregate and Roman numeral
checks, 24 aggregate filter observations and 124 number picture checks.
The new probe covers empty and all-NULL groups, mixed inputs, HAVING,
FILTER, boolean expressions, qualified calls, text and binary results,
and SQLSTATEs for invalid arguments and contexts.

The unchanged WITH query from `numeric.sql` returned true across the full
1 through 3999 range. Separate checks compared the padded uppercase and
unpadded lowercase strings with PostgreSQL for each integer. The existing
Roman formatting and parsing logic needed no changes.

This slice leaves boolean window aggregates and DISTINCT arguments outside
its scope. The checks establish individual query behavior. They confer no
full upstream regression pass or durability credit.
