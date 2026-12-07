# Catalog-aware regclass

Slice 011b24 adds PostgreSQL type OID 2205 with a four-byte unsigned relation
identity. Values store only that identity, never a cached display name. The
[relation registry](RELATION-IDENTITIES.md) supplies real table and sequence OIDs.

Explicit name casts resolve real objects in the supported public/pg_catalog
namespace. Numeric input may denote an absent object; zero displays as `-`.
Output uses the execution's registry snapshot to print a visible, correctly
quoted name, or the numeric OID if the object is absent. Stored references do not
prevent deletion and cannot retarget a newly created object with the same name.

Unknown literal casts bind early. Text/name expressions resolve at execution,
and typed regclass parameters resolve at Bind. Result output carries an owned
registry snapshot so a later concurrent DROP cannot change already produced
rows. Prepared SELECT row snapshots and relation-name resolution use separate
contexts: referenced relations need not appear in FROM.

The supported sequence calls and defaults accept explicit regclass literals,
including `nextval('public.ids'::regclass)`. Sequence operations validate existence
and kind and retain the existing default dependency rules. The relation OID and
the internal sequence value identity remain distinct.

## Bounds

- Only actual user tables/sequences and the implemented pg_type/pg_range system
  relations resolve. Dynamic pg_class, arbitrary schemas and search_path are not
  implemented by this slice.
- A dropped named target invalidates a prepared literal plan with `0A000` until
  the client prepares again. PostgreSQL can replan it; that difference receives
  no parity credit. Runtime text casts resolve against the current registry.
- General column defaults containing regclass casts are rejected, including
  casts nested inside another result type. PostgreSQL tracks dependencies for
  constant regclass defaults, which this implementation does not yet support.
  Sequence-backed defaults use the existing dedicated dependency implementation.
- COPY into regclass columns and implicit unknown-name INSERT assignment are
  rejected. Explicit casts work for supported INSERT expressions.
- Sequence arguments remain literal forms. Runtime name expressions such as
  `nextval('ids'::text::regclass)` are rejected, including in defaults, rather
  than being resolved at prepare time with incorrect dependency semantics.
- This does not qualify a complete Discourse import, replay or application boot.

## Qualification

`tests/regclass_cases.py` compares SQL and wire behavior against pinned PostgreSQL
18.7. Arbitrary user OID numbers are checked per server, not compared between
independent allocators. Stale-plan and unsupported-feature checks are reported
separately. Storage tests exercise WAL/checkpoint restart, drop/recreate, sequence
ownership, corrupt identity payloads and dependency-bearing default injection.
The unchanged ActiveRecord driver also
exercises explicit casts, prepared runtime casts, stored references and generated
IDs. Qualification passed 1,636 SQL comparisons, 165 engine plus 7 runner Rust
tests, 15 Python tests, 66 storage tests and all existing wire/transaction checks.
The focused slice contributes 53 SQL comparisons, 39 exact conversations and 33
parameter/error-phase conversations. Lifecycle invariants use per-engine OIDs.

Commands, retained artifact hashes and explicit parity boundaries are in the
[milestone report](../evidence/milestones/011b24-regclass-type.json). Whole unchanged
upstream coverage remains 2/235; the full upstream schedule was not rerun.
