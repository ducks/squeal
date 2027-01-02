# Bootstrap trigger signatures

The existing metadata extractor includes all pg_proc entries with the
trigger return type and follows support function links. This covers the
referential integrity checks, unique key rechecks and text search update
triggers even without user-defined pg_trigger rows. Live executable
routines remain authoritative when a signature already exists.

The additional descriptors supply catalog metadata only. Calling a
trigger procedure still requires an implemented trigger execution path.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
python3 tests/catalog_link_data.py --write
cargo build --bin squeal
python3 tests/catalog_link_data.py
python3 tests/bootstrap_triggers.py
python3 tests/catalog_links.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The extractor reproduced all 17 added signatures from the pinned
PostgreSQL 18.7 server. Both WAL modes matched six trigger catalog
observations. The existing 55 catalog link comparisons, lint and 514
unit tests passed with six ignored.
