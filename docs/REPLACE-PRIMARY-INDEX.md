# Atomic primary key replacement

A single ALTER TABLE can drop the current primary key and adopt an
existing unique index. The staged catalog isolates both changes
until validation succeeds. Other multiple action statements remain
unsupported.

Both WAL layouts matched 38 PostgreSQL 18.7 observations including
a failed replacement, rollback, successful rename and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/adopt_index.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The isolated unit run passed 514 tests with six ignored.
Two unrelated partial integer staging budget assertions failed and
are addressed in slice 896.
