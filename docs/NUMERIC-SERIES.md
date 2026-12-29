# Numeric generate_series

Two or three arguments with at least one numeric operand select the numeric
overload for supported integer, numeric and unknown inputs. The first value
retains the start scale. Exact addition incorporates the step scale on later
rows. A missing step defaults to one. A NULL input yields no rows. Zero steps,
NaN and infinities raise SQLSTATE 22023 with the operand identified.

Comma-separated FROM series can reference preceding columns. Each dependent
scan receives the current row and the remaining allowance for the combined
result. Materialized scans retain the 10,000-row and 32 MiB value limits.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_series.py && python3 tests/integer_series.py && python3 tests/explain_series.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

PostgreSQL 18.7 and Squeal matched on 30 numeric observations including
parameter OIDs, result metadata, exact rows, variable bounds and error
messages. Separate Squeal checks observed 54000 on oversized standalone,
dependent and memory-heavy series. The 15 integer comparisons and 25 integer
plan and result checks also matched. Rust passed 478 tests with six ignored.
Python passed 26 tests. Lint passed on the earlier toolchain above.

## Gaps

Squeal's 4096 decimal bound still excludes the upstream maximum-size case
using 10 raised to 131071. This slice does not implement general LATERAL
joins, dependent scans through the streaming view cursor, timestamp series
or numeric EXPLAIN estimates. The probes confer no full numeric regression
pass or durability credit.
