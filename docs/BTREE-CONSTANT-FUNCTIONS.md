# Constant SQL function B-tree keys

Slice 753 extends routine-backed ordered indexes to zero-argument,
immutable SQL functions returning integer. The index captures the
function dependency and binds the expression against the captured
registry on rebuild. Every row retains its own ordered position even
when all keys are equal. The existing one-column PL/pgSQL path is
unchanged.

This scope excludes other signature shapes, arbitrary expression trees
and use of volatile routines. Squeal rejects a volatile declaration even
when a constant body could be inlined.

## Verification

Inside nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal -j2
python3 tests/btree_constant_functions.py
python3 tests/routine_indexes.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 17 PostgreSQL 18.7 observations. The native
volatile declaration check and 22 existing index maintenance checks
also passed. Lint passed and 512 binary tests passed with 6 ignored.
The unchanged run pair-yLyuqU matched test_setup and the constant
expression section. The full btree_index file still differs on scan
plans, index options, casts, loops, larger series and ALTER diagnostics.
