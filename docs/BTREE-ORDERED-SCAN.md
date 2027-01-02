# Covered B-tree scans

When an ascending multicolumn index covers a query's projection and
comparison predicates, its sorted positions supply forward or reverse
key order. The leading keys can be unconstrained. Each row is still
checked against the complete predicates, including three-valued row
comparison. The pg_proc index includes argument types before namespace.

The scan walks stored positions rather than jumping between key groups.
Index Only Scan describes key coverage in this in-memory model.
Squeal reads column values from the referenced tuple and does not
simulate PostgreSQL visibility maps or physical index pages.

## Verification

Inside nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_ordered_scan.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 27 PostgreSQL observations including plans
and rows before and after restart.
Lint and 514 unit tests passed with six ignored. In pair-u8N7L1
test_setup passed. The covered multicolumn comparisons matched and
btree_index still differed on IN lists, absent create_index keys, pattern
plans and index options among other independent work.
