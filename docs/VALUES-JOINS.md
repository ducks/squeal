# Repeated VALUES scans

Slice 362 extends the [single VALUES scan](VALUES-CTE.md) to at most eight
references to one column-labelled VALUES CTE. Comma products and explicit
joins bind each reference as a derived source. A scan's column alias list
renames the leading columns while the remaining names come from the CTE.
The binder still checks duplicate table aliases, ambiguous columns and
excess labels.

Repeated scans copy the typed VALUES tree. To avoid evaluating volatile
expressions more than once, only literal rows with optional unary signs
and built-in integer, numeric, float, boolean or text casts are eligible.
Calls and other expressions requiring shared evaluation fail explicitly.
All source leaves must reference this CTE. Set operations, scalar subqueries
and membership subqueries in the consuming SELECT remain unsupported.

## Evidence

With PostgreSQL 18.7 installed under `.cache/reference`, this command passed
on the slice branch.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/values_joins.py && python3 tests/values_cte.py && python3 tests/constant_values.py'
```

Squeal matched PostgreSQL on 11 join checks, four single-scan checks and
12 constant VALUES observations. The join test compares successful protocol
frames and error SQLSTATEs. Five Squeal-only rejection checks cover calls,
a row containing a volatile expression, a scalar subquery and a ninth scan.

The numeric product and two-argument logarithm cases matched in scan order.
For the division and remainder query from numeric.sql, the same 42 rows
arrived in different order. PostgreSQL scanned the filtered right input
first and Squeal scanned the left input first. The focused differential
test uses an explicit `ORDER BY x2, x1` for that query. The unchanged
upstream output still differs and this slice claims no whole-file pass.
