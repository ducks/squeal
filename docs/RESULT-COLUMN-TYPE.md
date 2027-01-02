# Function result column references

A routine result may use a visible table column's %TYPE. The parser
resolves unqualified table names against the session catalog, including
temporary shadowing. A missing column produces 42703 before native
function resolution and never creates an implicit base type.

Support is limited to integer, bigint, boolean and text results for the
default administrative role. Other result types and schema-qualified
references remain open.

In nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
python3 tests/result_column_type.py && python3 tests/implicit_shell.py && python3 tests/fixed_io.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 8 result column observations,
12 implicit shell observations and 21 fixed base type observations.
Unmodified create_type after test_setup now first differs at diagnostics
for quoted type options.
