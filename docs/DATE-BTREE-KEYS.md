# Date keys in ordinary btree indexes

The captured leaderboard index on line 32828 orders scores by leaderboard
ID and date. The native date representation already compares signed days
in PostgreSQL order. Negative and positive infinity sort below and above
the finite range. The ordinary btree key validator now admits dates, so
builds, writes and recovery use the existing comparator, direction and
NULL placement rules without changing the storage format.

The change covers column keys. Date expressions, new predicate forms and
planner scans remain separate.

## Reproduction

Run inside the project Nix shell using the pinned PostgreSQL 18.7 build.

```sh
make lint test
cargo build --bin squeal && python3 tests/date_btree.py
```

The live test uses a row number to break ties and compares stored native
positions directly with four PostgreSQL ORDER BY results. Inputs include
BC and AD dates, both infinities, NULLs, duplicates and a leap day.
The test builds indexes over existing rows, inserts rows and sends COPY
in one-byte chunks. It kills and restarts Squeal with append and
preallocated WAL at checkpoint intervals 1 and 1000. After each restart it
checks index identity, inserts another batch and reads the saved positions
from a new checkpoint. The Rust test also swaps two stored positions and
checks that validation rejects the resulting order.

All 16 position comparisons across four restart configurations passed.
Lint, 384 Rust tests and 22 Python unit tests passed on this branch. The
standard command ignored six Rust tests. Full storage, SQL differential,
dump replay and upstream regression suites were outside this focused run.

## Combined replay

On the merged engine at `4488bba`, lint, 386 Rust tests and 22 Python tests
passed. The index target matched 243 statements and 16 date order checks.
The combined case verifies atomic writes under a date and lower expression
key with a text-cast predicate. Strict replay created 137 indexes and
stopped on the double precision score at line 32975 (0A000, psql exit 3).

```sh
make lint test test-unique-indexes
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-index-replay-011b98/strict --timeout 1800
```
