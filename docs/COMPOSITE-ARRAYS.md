# Named composite arrays in SQL routines

A named composite array carries its element OID and companion array OID.
The binder checks the named row fields and the append operation preserves
the lower bound of an existing one-dimensional array. SQL routines can use
an empty array or a previous result as their next input. DROP TYPE checks
the array dependencies in the routine signature.

In the Nix shell, run

```sh
cargo build --bin squeal && python3 tests/composite_arrays.py
python3 tests/composite_ranges.py
make lint
```

All 26 composite array observations and 51 existing composite range
observations matched PostgreSQL 18.7 in each storage layout. Tests include
strict and nonstrict SQL functions, escaped text and null fields, nested
calls, multidimensional append rejection, routine recovery and type removal.
Lint passed.

The arrays are transient. Stored composite array columns, binary composite
array inputs and nonempty composite array string literals remain unsupported.
The aggregate definition and execution paths need separate verification.
