# Copy CHECK and NOT NULL comments with LIKE

LIKE INCLUDING COMMENTS now transfers descriptions to reproduced
CHECK and NOT NULL constraints. It skips CHECK descriptions unless
the corresponding constraints were requested. Index comments still
require a separate copy operation.

Both WAL layouts matched 13 live PostgreSQL observations after dropping
the source table.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_constraint_comments.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
