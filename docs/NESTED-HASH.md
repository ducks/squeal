# Route nested hash partitions and enforce ancestor bounds

A hash partition can declare a single hash subkey. Direct leaf writes and restored rows must satisfy each ancestor, with the existing eight-level bound on partition trees. Both WAL layouts matched 18 PostgreSQL observations including nested dispatch, direct invalid leaf inserts and restart. Mixed hash and range nesting and attachment of existing hash subtrees remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/nested_hash.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
