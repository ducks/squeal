# GIN entry metadata

A GIN array attribute contains an element key. The heap keeps its
array type. The index catalog now exposes the element's storage and
type, including each attribute of a multi-column index. Explicit
fastupdate and pending limit values are visible through pg_class.
Index definitions use the same quoting rules as B-tree options.

Options retain the engine's canonical order and normalized on/off
values. Original Boolean spellings and option order are outside this
slice. This change covers array keys and leaves hash and text search
keys unchanged.

PostgreSQL 18.7 matched 18 description and 30 pending-list checks
per WAL layout including restart.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gin_description.py
python3 tests/gin_pending.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The binary unit suite passed 515 checks with six ignored
and one stale negative assertion for a descending unique key. Slice
875 covers that assertion.
