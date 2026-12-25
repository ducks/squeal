# Durable unique indexes

Slice 011b86 follows durable primary keys. The prior dump replay stopped at line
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
These probes are reference-only, with no native compatibility credit.

Native foundation now stores bounded unique-index definitions on tables and
includes index identities in snapshot retention, validation and table cleanup.
INSERT/COPY enforce stored definitions using typed composite keys and the chosen
NULL policy. Primary and unique indexes share a bounded retained-key budget.
Catalog validation rejects missing identities, malformed columns, unsupported
JSON key types and rows violating retained uniqueness.

Kernel tests exercise NULL-distinct/equal behavior, repeated index columns,
combined memory bounds, serialized reload, atomic INSERT/COPY rejection and
DROP TABLE cleanup.

Named `CREATE UNIQUE INDEX ... ON ... [USING btree] (columns)` now executes
through simple and prepared protocols, with optional NULLS DISTINCT/NOT DISTINCT.
DROP INDEX respects table/constraint/view dependencies, removes identity metadata
and preserves transactional rollback. The normal durable identity reservation
path is used, not a private index OID allocator.

`make test-unique-indexes` passes 41 live SQL row/SQLSTATE comparisons plus
prepared CREATE/DROP/INSERT and fragmented COPY checks. All 103 primary-key
comparisons also pass. Real-process restart checks cover both NULL policies,
checkpoint intervals 1/1000 and both append/preallocated WAL layouts, including
uncommitted DROP/CREATE/write rollback and committed DROP persistence.

Commands: `make lint test test-unique-indexes test-primary-keys`,
`python3 tests/storage.py StorageTest.test_unique_indexes_survive_recovery`, and
`python3 tests/preallocated_storage.py PreallocatedTest.test_unique_indexes_survive_recovery`,
inside Nix. Logs: `/tmp/squeal-unique-ddl-units.log`,
`/tmp/squeal-unique-ddl-live.log`, `/tmp/squeal-unique-ddl-recovery.log`.

## Generated names and publication faults

Omitting the name in `CREATE UNIQUE INDEX ON t (a,b)` produces `t_a_b_idx`.
Repeated columns receive distinct labels, existing relations force numeric
suffixes, and each component is clipped on UTF-8 boundaries within 63 bytes.
The 59 live comparisons include collision handling, rollback and name reuse,
repeated columns, multibyte clipping and enforcement after dropping one index.

The recovery checks now use generated names for committed indexes. The fault
tests exercise CREATE and DROP together with a row write at 12 fault points
on append WAL and 13 on preallocated WAL. All 50 unique-index cases passed,
as did the primary-key cases using the same harness. Each restart checks rows,
index identity and duplicate enforcement. A second restart checks that the
recovered state survives another catalog write.

The full SQL differential run matched 2,074 statements. The known constant
cast error timing difference remains (PostgreSQL Bind, Squeal Execute).

Commands run inside Nix

```sh
make lint test test-unique-indexes
make test-sql
python3 tests/storage.py StorageTest.test_unique_indexes_survive_recovery
python3 tests/preallocated_storage.py PreallocatedTest.test_unique_indexes_survive_recovery
cargo build --bin squeal --features fault-injection --target-dir target/faults
python3 tests/storage.py StorageTest.test_primary_key_publication_faults StorageTest.test_unique_index_publication_faults
python3 tests/preallocated_storage.py PreallocatedTest.test_primary_key_publication_faults PreallocatedTest.test_unique_index_publication_faults
```

## Final qualification

The catalog accepts 1,024 unique indexes across tables. Creating one more
fails atomically with 54000. Dropping an index frees a slot. The per-index
limit is 32 key columns. Recovery rejected 14 checksummed corruptions across
append WAL snapshots and checkpoints, including invalid key lists, missing
and duplicate identities, duplicate rows and conflicting NULL policy.

The release build replayed the unchanged dump through 401 COPY commands
(6,302 rows) and three unique indexes. psql exited 3 at line 32037 with
42601 on `CREATE INDEX by_link ON public.topic_link_clicks USING btree
(topic_link_id)`. The replay did not time out. Full restore, general
nonunique indexes, expressions, predicates and planner index scans remain open.

```sh
make lint test test-storage
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-unique-indexes/strict --timeout 1800
```
