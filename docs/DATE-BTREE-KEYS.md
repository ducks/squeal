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
