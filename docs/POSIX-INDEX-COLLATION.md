# POSIX unique keys

Unique text and varchar keys store their POSIX collation and show
OID 951 in pg_index. These keys use bytewise equality. Explicit
non-default collation or pattern sorting disqualifies an index from
constraint adoption. Other collations and POSIX-specific conflict
targets remain outside this change.

Both WAL layouts matched 53 PostgreSQL 18.7 observations including
collation metadata, duplicate rejection and adoption diagnostics.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unique_order.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 516 server tests passed and six were ignored.
