# Text search GiST keys

Each tsvector key accepts a signature length of 1 through 2024 bytes,
defaulting to 124. Squeal builds a bitmap of hashed lexemes from the heap
snapshot for each key and keeps the chosen lengths through rebuilds and
recovery. SQL index definitions omit the default opclass when it has no
parameters. The planner still scans heap values for text search. These
signatures are internal and do not implement PostgreSQL page storage.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal && python3 tests/tsvector_gist.py && python3 tests/gist_multi.py && python3 tests/gist_options.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 for 17 text search observations
including invalid lengths, per-key definitions, concurrent rebuilds and
restart. The existing multicolumn and storage option checks matched on
19 and 17 observations respectively in each layout.
