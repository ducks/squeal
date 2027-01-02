# Foreign key links across reindex

Concurrent replacement updates referencing key OIDs inside the staged
catalog, including references held by the table under maintenance.
Both WAL modes matched all 24 observations covering parent deletion,
duplicate keys, missing parents, index and table rebuilds, and restart.
The 15 storage comparisons also matched PostgreSQL 18.7.
Partitioned keys and cross-session locking are separate work.

Run in nix-shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_references.py && python3 tests/reindex_storage.py && make lint
```
