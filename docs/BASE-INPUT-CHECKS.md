# Base input function diagnostics

An input function that raises an error directly interrupts
pg_input_is_valid. The widget codec used by the pinned regression module
has this behavior. Array validation uses the ordinary array reader for
quoting, dimensions and nulls, then checks non-null values with the
declared element codec. Invalid array framing returns false.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/base_input_checks.py
make lint
```

PostgreSQL 18.7 matched 15 observations per layout across restart. The
unchanged create_type replay reached the two temporary row input checks.
Stored arrays of arbitrary application-defined types and row input remain
outside this comparison.
