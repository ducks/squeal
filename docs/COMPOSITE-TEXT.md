# Composite values in text format

Slice 1357 parses text into the registered composite descriptor and uses the
type input conversion for each non-null field. Quoting, escaped separators,
empty strings, nulls, arity errors and malformed input were compared to
PostgreSQL. Explicit casts to text use record output. Both layouts matched
21 observations each including restart and SQL function calls, plus 14
existing row-type column checks. Nested composite attributes and anonymous
record input remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/composite_text.py
python3 tests/rowtype_columns.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
