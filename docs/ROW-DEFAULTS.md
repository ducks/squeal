# Table row constants in column defaults

Slice 1361 binds a direct literal cast to a table row type in the staged
CREATE TABLE catalog. The stored value retains the original descriptor
identity and a conversion step to text. Recovery checks each record
against that descriptor, ALTER and DROP identify dependent defaults,
and removing the containing table releases the dependency.

Each layout matched 13 observations on PostgreSQL and Squeal including
default insertion before and after restart, dependency errors, and
successful alteration after cleanup. Twenty function default observations
also matched per layout. Nested casts and general row expressions in
unregistered table row types remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/row_defaults.py
python3 tests/function_arg_defaults.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
