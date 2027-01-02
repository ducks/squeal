# Numeric modifiers on application-defined columns

Base type declarations using the numeric modifier handlers can decorate
a column with precision and scale. The parser shares numeric validation,
and pg_attribute and format_type use the stored modifier. Recovered
modifiers must match a compatible type and round-trip through numeric
decoding. Dropping a column updates the remaining slot numbers.

Run in a Nix shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0

```sh
cargo build --bin squeal
python3 tests/base_typmods.py
python3 tests/fixed_io.py
make lint
```

PostgreSQL 18.7 matched 14 modifier observations and 21 fixed I/O
observations per layout. The checks cover restart, negative scale, bad
arity and the canonical text representation. The create_type replay
reports the expected error on the three-argument declaration, then
fails to resolve a public base type inside the temporary catalog.
Temporary columns, LIKE propagation and general modifier functions
remain separate work.
