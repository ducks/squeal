# Binary cast descriptors

Slice 593 adds the 64 built-in binary casts from the pinned PostgreSQL
18.7 pg_cast catalog alongside user-defined casts. The descriptors carry
the OID, source, target and coercion context. The regression module's
binary_coercible implementation now uses the same descriptors for
implicit built-in casts. It excludes assignment-only entries and retains
separate identity and polymorphic checks.

Run these commands in the Nix shell with the pinned reference build.

```sh
python3 tests/binary_cast_catalog.py --write
cargo build --bin squeal
for t in binary_cast_catalog create_cast operator_kinds vector_expansion regress_module catalog_sanity type_sanity; do
    python3 "tests/$t.py" || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

All 11 binary cast checks matched PostgreSQL, including the seven pg_cast
queries in opr_sanity. The test checks implicit
coercibility by calling the regression module on each binary descriptor.
The existing cast suite matched 46 observations per WAL layout. All 22
operator catalog, 19 vector expansion, 95 regression module, nine catalog
sanity and 99 type sanity observations also matched.
Lint passed along with 496 Rust tests and 26 Python unit tests. Six Rust
tests were ignored.

Running the [operator sanity diagnostic](OPERATOR-SANITY.md) on a fresh
server in pair-vYUT0X passed test_setup. The unchanged opr_sanity output
still differed by 311 inserted or deleted lines, down from 327 in slice
588. Correlated ARRAY projections, missing operators, access method
validation and incomplete aggregate and operator class metadata remain.
The pg_cast inventory still omits built-in function and I/O casts.
Catalog descriptors alone do not extend SQL coercion behavior.
