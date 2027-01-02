# Unique B-tree sort options

Persist sort direction and null placement per key when they differ from
defaults, including after restart. Expose them in pg_index, pg_get_indexdef
and the index property functions. Equality and duplicate errors use the
existing unique keys. Nondefault key ordering disqualifies a unique index
from adoption as a primary key or UNIQUE constraint. Unique keys still
use the existing enforcement structure. Ordered scans and explicit null
placement in SELECT are separate.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/unique_order.py && python3 tests/btree_dedup.py && python3 tests/unique_attach.py && python3 tests/reindex_btree.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 28 order, 27 grouping, 25
constraint attachment and 39 reindex observations each. Lint passed.
