# Atomic operations regression export

Slice 258 adds the test_atomic_ops() boolean export to the restricted
regression module. It checks flag transitions, acquire and release through
compare-exchange, guard bytes surrounding the lock, and 32-bit and 64-bit
fetch, exchange, wrapping arithmetic and bitwise operations. A failed check
produces XX000.

The test uses Rust atomic primitives. It checks Squeal's local implementation
on the build target. It does not execute code from the PostgreSQL shared
library or test PostgreSQL-specific spinlock backends. The configured library
must declare the symbol before a SQL function can bind it.

## Reproduction

Run inside the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/regress_module.py
RUST_MIN_STACK=8388608 make lint test
```

The paired test binds the export to a different SQL function name and
executes it twice alongside the other supported module functions.
