# Transaction-relative time inputs

Slice 519 covers the time and timetz inputs in PostgreSQL 18.7 type_sanity.sql.
The live comparison extracts the four now casts from the pinned statement
into a focused CREATE TABLE AS and checks the stored values against that
transaction's clock. It repeats the checks in UTC, Los Angeles and Kathmandu.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/time_now.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/time_input.py && python3 tests/timetz.py && python3 tests/expression_compat.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 48 live observations matched, including typed input functions, precision
zero through six, text casts, INSERT and bound parameters. The adjacent
tests passed 66 time comparisons, 98 timetz comparisons, nine wire
conversations, restart checks and 57 SQL value function observations.
Both strict lint runs passed.

Only the standalone now keyword is added. Time expressions involving extra
zone names or other relative keywords have no new coverage. The focused
comparison does not claim the full core type table or regression file.
