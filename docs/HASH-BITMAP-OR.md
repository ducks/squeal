# Hash bitmap unions

A two-arm disjunction may combine hash bucket scans in the page
bitmap executor. Each position is visited at most once. Hash values
can collide even on exact pages, so the original predicate is always
checked before returning a result or advancing a count. Compound
Boolean trees beyond the existing pair executor are out of scope.

Lint passed. Both WAL layouts matched PostgreSQL 18.7 on 92 hash
index checks and 74 bitmap checks, including colliding keys, repeated
arms and a count plan.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/hash_indexes.py
python3 tests/bitmap_ops.py
make lint
```
