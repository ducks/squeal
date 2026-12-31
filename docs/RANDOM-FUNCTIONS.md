# SQL random functions

A connection owns one stream for random(), random(min,max),
random_normal(mean,stddev) and setseed(). Each transaction borrows that
stream through its execution identity. Rollback discards database changes
while preserving the position of the stream. Separate connections have
independent streams, including for extended protocol execution.

The binder selects integer, bigint or exact numeric ranges from the
argument types. Ambiguous overloads fail. The parser accepts named
bounds and normal parameters. Normal defaults are zero and one.
All calls are volatile and strict. See [random stream](RANDOM-STREAM.md)
for the generation algorithms and their bounds.

## Verification

Run in the Nix shell with the pinned PostgreSQL 18.7 reference installed.

```sh
cargo build --bin squeal
python3 tests/random_functions.py
python3 tests/random_order.py
python3 tests/routine_languages.py
python3 tests/catalog_descriptions.py
make lint
RUST_MIN_STACK=8388608 make test
```

The session test matched 23 observations, including interleaved
connections, SQLSTATEs, NULL inputs, extended execution, rollback and
subsequent draws. The ordering test matched six query shapes. Catalog
checks covered 713 builtins and 719 descriptions. Lint passed, as did 493 Rust and 26 Python tests.

## Limits

This stream is for SQL sampling and simulation. Cryptographic randomness
and UUID generation use separate facilities. Random state ends with the
session. Internal expression evaluation without a session can generate
unseeded values and rejects setseed. Some overload errors have simplified
diagnostics. Catalog defaults use SQL source in place of serialized
PostgreSQL parse trees. The full random regression additionally requires
procedural assignment and window expression support.
