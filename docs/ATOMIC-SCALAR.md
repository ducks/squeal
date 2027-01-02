# Single SELECT atomic SQL functions

Slice 1360 compiles a single SELECT between BEGIN ATOMIC and END using
the SQL scalar function compiler after binding the function signature.
Explicit composite string constants are checked against their result
descriptor at creation and on reopen. A stored row constant blocks
altering that row type until the function is removed.

Each storage layout matched 13 observations including malformed input,
a scalar calculation with a named argument, results and dependency
checks before and after restart. All 20 function default checks and 21
atomic procedure checks also matched per layout. Multi-command scalar
blocks and dependencies inside arbitrary expressions remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/atomic_scalar.py
python3 tests/function_arg_defaults.py
python3 tests/atomic_procedures.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
