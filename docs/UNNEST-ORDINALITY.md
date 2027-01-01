# Array expansion with ordinality

Slice 698 accepts WITH ORDINALITY after an array unnest in FROM.
The extra bigint column starts at one and resets for each lateral input,
regardless of the source array's lower bound. It participates in
ordinary function column aliasing. The array subscript binder accepts
bigint values through a checked conversion to integer.

## Verification

Inside nix-shell with the pinned PostgreSQL installation, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unnest_ordinality.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
python3 tests/sql_differential.py --array-only
```

All 13 observations matched per WAL layout, including names and type
OIDs of successful queries, null elements, empty arrays, lateral
references, restart, and the SQLSTATE and message for an overflowing
index. PostgreSQL can detect a constant overflow before describing the
result. Squeal currently sends the descriptor before that error.

Lint passed and 504 server tests passed with six ignored. The array-only
suite matched 33 statements, 58 protocol conversations, 18 error cases,
900 randomized conversations and persistent scripts.

## Limits

This slice handles one array argument. It does not add ordinality to
other table functions or combine multiple arrays. The BRIN record
blocks depend on separately developed procedural support.
