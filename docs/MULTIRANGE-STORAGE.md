# Numeric multirange storage

A nummultirange column stores the canonical ordered components. Checkpoint
and WAL values use a bounded text literal. Replay parses each range and
checks its spelling before checking the entire component sequence. It
rejects empty components, unsorted input, overlap, adjacency and invalid
types. Two ranges that exclude a shared endpoint remain separate. The
row delta comparison preserves display scale when an update changes
1.0 to 1.00 without changing SQL equality.

Btree ordering compares lower and upper bounds in sequence. A shorter
prefix sorts first. Hash indexes combine the component hashes in order
and recheck heap values for equality. The component keys ignore numeric
display scale. Ordinary index probes accept a constant constructor as
well as a literal key. Operator class and family identities use the
PostgreSQL 18.7 catalog.

## Reproduction

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_storage.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/hash_indexes.py && python3 tests/hash_opclasses.py && python3 tests/multirange_unnest.py && python3 tests/numrange_indexes.py && python3 tests/range_aggregates.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal numeric_multirange_storage_requires_canonical_components'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The storage test compares result columns, ordered rows, index plans,
typed text parameters and binary results against a separate live
PostgreSQL instance. It includes statements from multirangetypes.sql
lines 99–166 and 583–620. The tests reopen append WAL with checkpoint
interval 1000 and preallocated WAL with checkpoint interval 1. They
exercise defaults, CTAS, rollback, updates, deletion, index rebuilds,
duplicates, gaps, scale, infinities and NaN.

Each layout matched 212 observations, including all 87 statements
from the two selected upstream blocks. Successful queries compare
column names, OIDs and modifiers. Failed queries compare SQLSTATE,
message, detail, hint and position. Existing tests matched 72 hash
index, 38 hash class and 144 numeric range index observations per
layout, along with 344 multirange and 232 range aggregate checks.
The aggregate suite now checks the unsupported date and integer
multirange storage cases. Numeric CREATE TABLE and CREATE TABLE AS
have positive coverage in the new suite. The canonical storage unit
test passed. Strict lint passed with Rust 1.99.1 and 1.86.0.

## Limits

Other multirange column types remain unsupported. The pg_type inventory
does not yet include multirange input functions. GiST, unique multirange
keys and binary multirange parameter input remain open. The checks cover
SQL results and restart behavior. They do not establish a whole upstream
file pass or general crash safety. For the reversed numeric bounds at
line 137 Squeal sends a row description before reporting 22000, while
PostgreSQL reports the error first.
