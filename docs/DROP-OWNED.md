# DROP OWNED on supported relations

Slice 261 checks membership in every target role before changing a candidate
catalog. It drops dependent views before tables and owned sequences, checks
surviving dependencies, and removes grants to the target roles. Grants made
through lost grant options are pruned by tracing the remaining grant-option
paths from the owner. Internal catalog changes publish together.

Serial sequence owners track table owner changes. A role with database CREATE
may create an empty schema. A role with schema CREATE may create a sequence,
and a relation owner may set a default and attach an owned sequence.

This slice covers regular tables, serial and standalone sequences, ordinary
views, empty user schemas and supported grants. Explicit CASCADE, cyclic
dependencies and non-relation types require additional work.

## Verification

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/drop_owned.py
make lint test
```

The paired test compares 34 observations, covering a multi-role denial,
rollback, grant chains, serial owner changes and restart.
