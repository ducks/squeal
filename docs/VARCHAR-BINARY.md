# Varchar binary support functions

Support the strict, stable internal send and receive signatures used
with a shell type. Validate the referenced layout on invocation. Send
returns the UTF-8 bytes of the stored string. The receive helper checks
UTF-8, rejects embedded zero bytes and applies the declared length.

Use a Nix shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0

```sh
cargo build --bin squeal
python3 tests/varchar_binary.py
python3 tests/varchar_base.py
make lint
```

PostgreSQL 18.7 matched 12 binary handler observations and 10 base
type checks per WAL layout across restart. The checks cover declaration
and invoking the send function. The internal receive signature cannot
be called from SQL. Connecting it to type-level binary I/O and validating
other client encodings remain open.
