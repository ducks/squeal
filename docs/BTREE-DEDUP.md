# B-tree item grouping options

An ordinary B-tree index on a single integer key can retain one search
directory entry per distinct key. With deduplicate_items disabled it
retains one entry per indexed position. Both variants preserve every
tuple position. Unique indexes preserve the option and enforce the
same uniqueness rules in both modes. The option also survives recovery
and appears in pg_class and pg_get_indexdef.

The directory has no PostgreSQL page or posting-list representation.
Other key types still retain all positions. This slice does not add
unique-index fillfactor or support changing the option through ALTER.

## Verification

Inside nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_dedup.py
python3 tests/unique_pattern.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

In pair-sHA5xL test_setup passed and the ordinary option was parsed.
Both unique indexes built and the explicit DROP succeeded. The
btree_index file still differs on collated text opclasses, comparison
plans, casts, anonymous loops, series limits and expression keys.

After integration with the unique text operator classes, both WAL modes
matched 27 grouping and 48 unique pattern observations. Lint passed and
513 unit tests passed with six ignored.
