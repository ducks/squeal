# Wide physical tables

Ordinary tables now permit 1600 attributes. A single direct heap scan
can read those slots, including projections of only the first and last
columns. Cross joins and inherited layouts retain their previous limits.
The regression test checks successful widths through 1600, atomic rejection
at 1601 and validation of an over-wide stored descriptor.

Both WAL layouts matched nine PostgreSQL observations across restarts,
covering sparse insert, a 1600-field wildcard, high-numbered attributes and
the PostgreSQL error on the first excess field. This does not broaden
assignment-list, inheritance or prepared parameter limits.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/wide_heap_columns.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 517 server tests passed and six were ignored.
