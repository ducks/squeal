# Temporal arithmetic and OVERLAPS

Slice 583 covers date and clock combinations, conversions between clock and
interval values, and SQL temporal pairs. Each pair uses either an end or a
duration. Squeal evaluates the start once, computes any duration-based end,
then orders the known endpoints. A shared boundary alone does not establish
overlap. Unknown bounds can leave the result unknown, even with equal starts.

The differential test compares 37 observations with PostgreSQL 18.7, checking
SQLSTATE, output names, type OIDs and rows. It exercises reversed endpoints,
point intervals, nulls, midnight wraparound, signed intervals and calendar days
versus 24 hours across both daylight transitions.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/temporal_overlaps.py'
TMPDIR=/tmp nix-shell --run 'make lint'
```

The existing fixed timezone and timezone view comparisons also matched all
74 and 94 observations respectively.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/fixed_timezone.py && python3 tests/timezone_views.py'
```

The local diagnostic ran the pinned pg_regress against Squeal using one
database in the order below. The first six tests passed. The 1,140 output
lines from the date arithmetic heading through the TEMP_TIMESTAMP creation
matched upstream exactly. Differences elsewhere in horology still prevent a
whole-file pass on this branch.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && bash /tmp/sqhor.sh target/debug/squeal'
# The local launcher uses --use-existing date time timetz timestamp timestamptz interval horology.
# Set out to the directory printed by the launcher.
part() { sed -n '/^-- date, time arithmetic/,/^CREATE TABLE TEMP_TIMESTAMP/p' "$1"; }
diff -u <(part .cache/core-reference/postgresql-18.7/src/test/regress/expected/horology.out) <(part "$out/results/horology.out")
```

Remaining limits include all-unknown pairs and mixed clock families. Additional
POSIX zone specifications require an ASCII alphabetic prefix, at most 31 bytes,
and valid Jiff rules. This slice does not establish complete PostgreSQL zone
grammar or general temporal function coverage.
