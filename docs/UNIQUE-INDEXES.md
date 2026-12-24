# Unique indexes, in progress

Slice 011b86 follows durable primary keys. The unchanged dump stops at line
32016: `CREATE UNIQUE INDEX associated_accounts_provider_uid ON
public.user_associated_accounts USING btree (provider_name, provider_uid)`.

The dump contains 904 index statements: 339 unique, 892 btree, 10 GIN and two
BRIN; 129 are partial. Those counts describe the workload, not supported features.
This slice starts with real unique btree column-key semantics; other index
methods, expressions and predicates remain explicit later work. Planner index
selection is separate from correct uniqueness enforcement.

Pinned PostgreSQL 18.7 reference probes demonstrate:

- Ordinary unique indexes permit repeated composite keys containing NULL.
- Fully non-NULL duplicates fail with 23505.
- NULLS NOT DISTINCT rejects duplicate NULL-containing keys atomically, leaving
  no index relation behind after failed creation.
- Rolling back DROP INDEX and writes made while it was absent restores
  uniqueness enforcement.
- DROP TABLE removes ordinary index identities.

Raw reference evidence: `evidence/runs/20261224-index-contract/reference.json`.
These probes are reference-only, with no native compatibility credit. No
unique-index implementation is claimed yet.
