# Access method property functions

Slice 721 reports PostgreSQL-compatible properties of built-in access
methods and their indexes. The index metadata snapshot retains method,
key count, ordering options and GiST operator class capabilities. A
session-local snapshot keeps temporary definitions separate. Unknown
properties, inappropriate scopes and missing numeric identities yield
SQL NULL.

These functions expose PostgreSQL method semantics. Actual Squeal plan
selection, physical storage and support for particular operators remain
separate. Custom access methods and operator classes outside the supported
index inventory are out of scope.

## Reproduction

Run inside nix-shell with PostgreSQL 18.7.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_properties.py
for t in index_attribute index_catalog index_discovery
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results

Both WAL layouts matched 45 new property comparisons, 33 catalog
observations and 45 discovery observations. The index attribute suite
matched another 43 observations. A supplementary local probe using
independently created indexes matched the amutils output. The probe
bypasses upstream prerequisite scripts and carries no compatibility
credit. The full schedule still needs the index-producing prerequisites.
Lint passed.
After correcting the NULL regclass signature in the inventory smoke test, 522 Rust and 26 Python tests passed with six Rust tests ignored.
