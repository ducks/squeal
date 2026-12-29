# Legacy NOT NULL storage checks

At `b46ead97`, Squeal stored required column numbers in `not_null`.
Commit `4594af8c` introduced names and format metadata. Commit `32fc4bf8`
later introduced constraint identities keyed by those names. The synthetic
legacy fixture removed the names and retained the dependent identities.
Startup correctly rejected that catalog with `invalid stored constraint identities`.

Slice 402 keeps that combination as a rejection case. The migration fixture
retains column numbers and omits both later metadata generations. Recovery
generates names, assigns distinct identities and enforces the required column.
A second startup compares the live `pg_constraint` rows with the persisted
names and OIDs and verifies the original row. Engine code is unchanged.

## Verification

On `c3f5a334`, the first command reproduced the identity failure. After the
fixture fix the second command passed all six focused storage tests, including
eleven corruption cases each for checkpoint and WAL recovery in the migration
test. The separate constraint catalog test passed 25 PostgreSQL comparisons
plus its OID and restart checks.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/storage.py StorageTest.test_named_not_null_legacy_migration_and_corruption'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/storage.py -k not_null && python3 tests/constraint_catalog.py'
```

The test synthesizes historical NOT NULL metadata in checksummed catalog
snapshots. It does not load a complete database directory from an old binary
or establish compatibility with every historical storage format.
