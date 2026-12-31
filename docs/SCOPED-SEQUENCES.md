# Schema-qualified sequences

Sequences in user schemas use the same namespace OIDs as tables and views.
Lookup accepts a qualified literal or regclass cast. In standalone SELECT
calls, ordinary unquoted search paths also resolve a sequence shadowing a
public sequence. Sequence-backed defaults follow the sequence identity
through schema rename. Their displayed SQL uses the current schema name.

A schema drop removes dependent views and tables before dropping its
sequences. The normal sequence dependency checks still run. A default
outside the dropped schema that references the sequence prevents cascade.
Squeal does not remove that default automatically. Existing limits on
scoped name length, sequence options, search paths and ownership remain.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/scoped_sequences.py && python3 tests/sequence_publication.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal sequence'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell --run 'bash /tmp/sqstats.sh target/debug/squeal'
```

The local pg_regress driver ran unchanged test_setup and stats_import
against a fresh Squeal server. The CREATE SEQUENCE statement and the
two statistics calls on that sequence matched PostgreSQL 18.7, including
the wrong-object-type diagnostics. The partition child options and
attribute statistics still differed on this branch. No file pass is
claimed.

All 46 focused observations matched per WAL layout through restart,
including search-path exclusion of public, regclass lookup, rollback,
renaming a schema with a dependent column default and schema recreation.
All 15 existing sequence publication checks and 23 sequence unit tests
passed.
