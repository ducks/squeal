# Large series assignments with integer promotion

A full-width INSERT SELECT from generate_series can retain integer
values directly when the target is wider. The bind phase validates
the target before visiting any input. An identity projection introduced
by a series column alias list is transparent. Filters, limits, grouping,
distinct, sorting and window operations retain normal query planning.

Primary key builds and uniqueness checks now use the table's 100,000-row
limit. The existing key and combined memory budgets remain in force.
The ordinary 10,000-row result limit and narrowing assignment checks
are unchanged.

## Verification

In nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/series_widening.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The binary suite passed 512 tests with 6 ignored. Both WAL
layouts matched 13 PostgreSQL 18.7 observations, including 12,000
inserted rows, recovery and overflow rejection. In pair-a2KyXT
test_setup passed. The unchanged btree_index workload built the
80,000-row primary key, deleted, vacuumed and inserted again. The file
still differs in other sections including plans, options, casts, column
diagnostics, loops and routine keys.
