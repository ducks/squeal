# Physical relation identity lookups

Relation snapshots retain each user heap or index's current filenode
and tablespace alongside allocation size. pg_relation_filenode reads
the current generation. pg_filenode_relation omits session-local files
and returns a regclass for a shared match. The default tablespace accepts
its explicit OID or zero.

PostgreSQL matched 22 observations per WAL layout across restarts,
including temporary lookups, nulls, a partitioned root, heap and primary
index identity, and concurrent reindex. Mapped bootstrap storage and
cross-database identities remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/filenode_lookups.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The e301a016 branch run passed lint and 516 server tests. Six tests were
ignored and the existing prepared-statement snapshot budget assertion
failed at prepared_statement_tests.rs line 168. Slice 1060 addresses the
snapshot overhead on the integration branch.
