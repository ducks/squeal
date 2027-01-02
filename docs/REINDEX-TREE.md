# Partitioned REINDEX

Slice 861 walks the partition attachment graph for REINDEX TABLE and REINDEX INDEX. Partitioned parents including empty subtrees keep their OIDs and have no storage to rebuild. Every ordinary target goes through the existing rebuild implementation in the staged catalog. Concurrent index replacement changes both identifiers. An ordinary rebuild changes only the storage generation.

All 42 observations on explicit three-level attachments, row visibility and storage identity matched PostgreSQL 18.7. The storage, transaction and dependency checks from slices 858 through 860 contributed 50 more matching observations. This branch includes the partial index budget correction 98bd78db. An earlier probe found that adding a partition after the parent index already existed did not automatically create a child index. The comparison uses explicit index creation and attachment as in the upstream partitioned REINDEX section. Automatic attachment and PostgreSQL's per-leaf commit boundaries remain open.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/reindex_tree.py
python3 tests/reindex_storage.py
python3 tests/reindex_check.py
python3 tests/partition_depend.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
