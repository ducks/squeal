# Unique text pattern keys

Unique B-trees store the positions of text_pattern_ops keys separately
from expression positions. Under the supported deterministic text
semantics, uniqueness compares exact strings, including trailing spaces.
The catalog exposes class OID 4217. Whole-index deparsing retains the
operator class, while single-column deparsing emits only the expression.

A duplicate lower() key previously reported a primary key violation.
The diagnostic now identifies the index, expression and conflicting
values. Explicit class inference in ON CONFLICT, other nondefault
classes and collation-qualified keys are outside this slice.

Run from the repository root in nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/unique_pattern.py && python3 tests/conflict_explain.py && make lint && RUST_MIN_STACK=8388608 make test
```

27 observations per WAL layout matched through restart and 13 related
conflict plan observations matched PostgreSQL.
Lint, 522 Rust tests and 26 Python tests passed. Six Rust tests were ignored.
