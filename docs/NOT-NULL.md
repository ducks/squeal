# NOT NULL constraints

Subsequent [named NOT NULL support](NAMED-NOT-NULL.md) preserves explicit and
generated names, with migration and recovery validation. The original slice
description below records its narrower scope.

Slice 011b16 adds unnamed column-level `NOT NULL` and explicit `NULL` declarations
to CREATE TABLE. Repeated matching declarations are accepted; conflicting ones
are rejected. Constraints are real stored schema metadata and survive WAL and
checkpoint recovery. Older unconstrained catalogs without the metadata field
remain readable as unconstrained tables.

INSERT enforces constraints after evaluating each complete row, before publishing
any rows from the statement. Explicit NULL and omitted columns both fail with
23502. Empty arrays and JSON/JSONB null are non-NULL SQL values and remain valid.
COPY uses the same typed write path, including when its column list omits a
required column. A failure aborts an explicit transaction through the existing
transaction machinery. Prepared writes check nullability at Execute, after
successful Parse and Bind. Changed nullability invalidates
an existing prepared INSERT or COPY plan rather than silently using stale rules.

Recovery validates constraint indexes against the stored columns and rejects
NULL in required columns even when a corrupt record has a valid checksum.
Snapshot accounting includes the retained constraint metadata.

Defaults, sequences, ALTER TABLE, named or table-level constraints, inheritance,
NOT VALID/NO INHERIT options, and pg_constraint/pg_attribute discovery remain
separate work. Constraint failures currently expose PostgreSQL's SQLSTATE and
primary message, but not its failing-row DETAIL or schema/table/column protocol
fields. Tests keep those partial diagnostic comparisons separate from exact
successful SQL and protocol comparisons.

## Validation

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --not-null-only'
nix-shell --run 'make test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
```

See [the milestone evidence](../evidence/milestones/011b16-not-null.json).
Full Discourse import, replay and boot remain unqualified. The upstream whole-file
score remains 2/235; the full schedule is not rerun for this constraint slice.
