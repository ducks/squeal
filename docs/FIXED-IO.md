# Fixed-length widget I/O

The configured regression library can declare the widget input/output
pair under application-defined names. Completion checks both signatures
and a 24 byte by-reference double-aligned layout with the numeric typmod
functions. Catalogs expose that layout. The Rust codec accepts numeric
coordinate triples and emits six significant digits in general format.

The current representation retains canonical text. Higher precision
geometry, permissive C numeric parsing, the containment operator, arrays,
and column type modifiers remain open. The separate int44 layout still
blocks create_type.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
python3 tests/fixed_io.py && python3 tests/implicit_shell.py && python3 tests/base_dependencies.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 12 fixed type observations,
12 implicit shell observations and 11 base dependency checks. The first
difference in a fresh test_setup and create_type replay moved to the
second fixed-length declaration.
