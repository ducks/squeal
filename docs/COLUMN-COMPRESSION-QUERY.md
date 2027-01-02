# Inspect direct heap attribute compression

The pg_column_compression projection checks a direct text, varchar or
bytea attribute for PGLZ eligibility and applies the heap compression
algorithm. Nulls, small attributes, external and plain storage and newly
constructed values report no compression.

Both WAL layouts matched 11 PostgreSQL observations across restart,
including compressible data and plain storage. This implementation derives
the result from the present policy and data. A later SET STORAGE change
can obscure the original policy of existing tuples. Nested expressions,
complex source plans and multi-column TOAST choices remain incomplete.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/column_compression_query.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
