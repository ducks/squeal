# Schema rebuilds

Staged table rebuilds process indexed tables in the resolved namespace.
The generation check rejects stale publication. Both WAL layouts matched
PostgreSQL 18.7 on 49 scope and catalog checks and 23 invalid index checks.
The comparison checks concurrent index identity changes in one schema
and unchanged identity in the other both before and after restart.
Lint passed.

This stages the supported indexes together. Per-table transaction
boundaries, system storage and temporary schema maintenance are outside
this slice.

Run in nix-shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_catalog.py && python3 tests/invalid_unique.py && make lint
```
