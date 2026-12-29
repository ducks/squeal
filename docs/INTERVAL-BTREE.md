# Interval btree indexes

Ordinary indexes sort intervals by the same 128-bit duration used for SQL
comparisons. A simple single-column interval index keeps the original values
in index order, including nulls. An index-only scan can return these values
without reading the base rows. Storing only a duration would lose the
distinction between one month and 30 days.

The directory is charged to the index budget and rebuilt from validated
positions on recovery. It adds no persisted fields. The covering path needs
a direct projection of the indexed column and no residual filter. Other
columns require heap access. This slice does not add unique interval indexes.

Run these checks inside the Nix shell with the pinned PostgreSQL build.

```sh
cargo build --bin squeal
python3 tests/interval_btree.py
RUST_MIN_STACK=8388608 cargo test --bin squeal ordered_index
make lint
```

All 130 observations per layout matched PostgreSQL 18.7, including forward
and reverse plans, equality and inequality scans, equivalent spans, updates,
rollback and recovery. The append layout used checkpoint interval 1000 and
the preallocated layout used 1. The unchanged interval script still differed
at the filtered average in this slice.
All 13 ordered index unit tests and strict lint passed.
