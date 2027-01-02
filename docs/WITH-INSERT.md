# INSERT SELECT with a read-only CTE

Slice 710 permits one direct SELECT common table expression as a source
for INSERT SELECT. The parser attaches the CTE to the input SELECT as a
derived relation. The existing INSERT executor handles column selection,
projection, constraints, RETURNING, rollback and recovery.

## Verification

Run inside nix-shell with the pinned PostgreSQL installation and the
[focused runner](BRIN-INTEGERS.md).

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/with_insert.py
bash /tmp/brin655.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
python3 tests/values_cte.py
python3 tests/recursive_cte.py
```

The 12 WITH INSERT comparisons matched each WAL layout, including
RETURNING values, completion tags and recovery after a duplicate key.
Four VALUES CTE and 22 recursive query comparisons also matched. Lint
passed. In focused pair-hvegIN, test_setup passed and both upstream
BRIN inserts projecting hash aggregates executed successfully. All three
BRIN files still differ on other behavior, including index classes,
planner output and missing prerequisites.

The server suite passed 506 tests with six ignored and one failure.
The snapshot budget test exceeded 20,000 bytes, also observed on the
independent slice 699. Slice 715 tracks this failure.

## Limits

This change covers read-only SELECT input. Writable and recursive CTEs
feeding INSERT, aliases with explicit CTE column lists, ON CONFLICT and
nested references to a CTE remain unsupported. Scalar routines still
require a read-only query in expression position.
