# Invalid concurrent unique builds

If a concurrent unique build finds duplicate keys, its definition
remains visible with indisvalid and indisready both false. The worker
publishes only a validated candidate that adds an invalid definition,
subject to the same catalog generation check as a successful build.
The original duplicate error reaches the caller. Ordinary builds
continue to discard the failed candidate.

The invalid index cannot participate in scans, uniqueness enforcement,
conflict inference or foreign key targeting. VACUUM FULL preserves the
invalid state. A regular REINDEX TABLE validates the rows and restores
both flags on success. The existing validation budget also applies to
repaired keys.

This covers duplicate-key failures during construction of standalone
indexes on durable tables. Other failure modes and PostgreSQL's staged
locking and visibility protocol are outside this slice.

Both WAL layouts matched PostgreSQL 18.7 on 23 failed-build, 33 drop
and 42 conditional-create observations. The first run found stale
pg_index rows after successful reindex. The corrected build invalidates
the cached catalog before reindexing.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/invalid_unique.py
python3 tests/drop_indexes.py
python3 tests/index_if_absent.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
Lint passed. The binary suite passed 516 tests with six ignored.
