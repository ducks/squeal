# Pre-registry relation stores

These two archives contain the original FORMAT, WAL and any checkpoint
written by Squeal revision `917671f9b76c77cb2f1413108166c2988ab1317c`,
the parent of the relation identity change. The test checks each archive
digest before extracting a fresh copy. Keep the archives frozen.

The former test dropped three registry fields from a modern catalog.
That left a newer TOAST OID on ledger. During recovery the original
migration allocator reused that OID for a relation and correctly rejected
the collision. The old format lacked both the registry and storage options.
Production recovery and validation are unchanged.

## Capture

The producer used the unmodified archived sources and locked dependencies.

```sh
TMPDIR=/tmp nix-shell --run 'mkdir -p /tmp/401old && git archive 917671f9 Cargo.toml Cargo.lock src | tar -x -C /tmp/401old && cd /tmp/401old && cargo build --offline --locked --bin squeal'
```

The debug binary SHA-256 was
`a09444821826e5848ec33892563625a91aeb78fe47ced5e673fe29824a58c60e`.
For each fresh directory, the Python storage test Server launched that
binary with the historical default append WAL and checkpoint interval
1 or 1000. The pinned psql client executed each command separately as
tester in postgres.

```sql
CREATE TABLE ledger (n int, label text);
INSERT INTO ledger VALUES (1, 'seed');
CREATE TABLE identity_owner (id int);
CREATE SEQUENCE identity_ids START 10;
ALTER SEQUENCE identity_ids OWNED BY identity_owner.id;
ALTER TABLE identity_owner ALTER id SET DEFAULT nextval('identity_ids');
INSERT INTO identity_owner DEFAULT VALUES;
```

After killing the server, the capture preserved the original files without
rewriting records or checksums. Only tar metadata was normalized.

```sh
for id in 1 1000; do
    (cd /tmp/401old/old-$id && tar --format=ustar --mtime=@0 --owner=0 --group=0 -cf - FORMAT db-*/*) | gzip -n > append-$id.tar.gz
done
```

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/storage.py -k test_relation_oid && python3 tests/toast_catalog.py'
```

All three relation identity tests passed. Both historical stores migrated
durably before the first user write. Another restart preserved the relation
and overflow OIDs, allocator position, seed row and owned sequence default
with values 10 and 11. All twelve corruption cases per store failed startup,
including a duplicate TOAST identity. The 29 TOAST catalog observations
matched PostgreSQL 18.7 and links survived restart.

This exercises two historical append stores. It does not qualify other
historical revisions, preallocated WAL, or a full upstream regression file.
