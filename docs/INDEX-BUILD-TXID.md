# Worker transaction identity

Each concurrent index operation carries a transaction identity from
the worker through catalog publication. A stale attempt is discarded
before retry with a fresh identity. Dropping a failed attempt aborts
its identity and a published successful attempt commits its identity.

The exercise uses an immutable Boolean predicate that executes a
scalar transaction ID request before returning. The stored index
survives restart. The comparison does not force a concurrent retry.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_build_txid.py
python3 tests/index_if_absent.py
python3 tests/invalid_unique.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

On each WAL layout the comparisons matched PostgreSQL 18.7 for 14 worker identity, 42 conditional index and 23 invalid index observations. The unchanged test_setup and create_index run via bash /tmp/create789.sh target/debug/squeal matched the worker transaction section. The earliest difference remains pg_get_indexdef on concatenation at line 1376. Raw run pair-o0eYez.

Lint passed. 516 server tests passed and six were ignored.
