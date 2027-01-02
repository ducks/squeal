# Track explicit heap selection on tables and partitions

Both WAL layouts matched twelve PostgreSQL observations including
plain CREATE TABLE, CTAS, explicit and implicit partitioned roots, leaf
storage and errors for missing and wrong-kind methods. The explicit
method identity persists in relation storage metadata. Only built-in
heap is selectable in this slice. Custom aliases and session defaults
require additional catalog resolution.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/heap_using.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
