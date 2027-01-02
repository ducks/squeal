# C collation for unique text indexes

A unique B-tree can mark individual text keys with COLLATE "C". Exact
string equality applies, including on lower() results. Index definitions
retain the collation before any operator class. The index catalog uses
OID 950 for C and the default text collation for unqualified lower and
md5 expressions. Other explicit collations remain unsupported here.

Run in nix-shell at the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/unique_pattern.py && python3 tests/conflict_explain.py && make lint
```

48 comparisons per WAL layout matched through restart, 13 related
conflict observations matched and lint passed. The initial catalog check
exposed a missing default collation on lower(). The rerun covers both
explicit and implicit choices. Conflict targets with explicit collation
are separate work.
