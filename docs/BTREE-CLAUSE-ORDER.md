# B-tree range condition order

When grouping index restrictions by key, ordinary range and row
comparisons preserve their input order. The equality comparison on the
same key follows these restrictions. This applies only to the supported
column and literal forms. General join equivalence classes remain
outside this slice.

## Verification

Inside nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_in.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup create_index btree_index/' /tmp/brin655.sh >/tmp/btree759.sh
bash /tmp/btree759.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Run pair-kJFVvt before this change had two btree_index differences,
both swapping the order of a scalar range and a row comparison.
Each WAL mode now matched 39 PostgreSQL observations including both
clause orders, ascending and descending scans and restart.
Lint and 515 unit tests passed with six ignored. The combined upstream
rerun pair-RTGNhN was still in progress at commit time.
