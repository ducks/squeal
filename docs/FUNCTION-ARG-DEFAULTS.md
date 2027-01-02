# SQL function defaults and table row types

Slice 1359 stores trailing string literal defaults on scalar SQL functions.
Creation and recovery validate the values against text and registered
table row types. Omitted arguments are supplied after overload selection.
Altering a row type used in a default is blocked even if only the
signature had previously referenced it. A text default on a function
returning the row type leaves that change possible.

The comparison matched 20 observations on each storage layout, including
restart, invocation with omitted and explicit arguments, catalog metadata,
malformed input, and dependency errors. Twenty row-type alteration checks
and 32 procedure argument checks also passed per layout. Named function
arguments, arbitrary default expressions, and polymorphic functions with
defaults remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/function_arg_defaults.py
python3 tests/rowtype_alter.py
python3 tests/procedure_arguments.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
