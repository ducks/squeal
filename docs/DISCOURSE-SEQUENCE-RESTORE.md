# Captured sequence restoration

Slice 011b40 qualifies sequence positions alongside the retained Discourse schema
and data. The earlier combined import deliberately excluded sequence positions.
A populated table alone does not establish that the next generated ID is correct.

`scripts/qualify-discourse-sequences.py` takes the retained dump and reference
manifest as explicit inputs. It loads original enum/table/sequence declarations,
ownership/default statements and COPY blocks, then all original setval calls.
Native halfvec is preprovided; PostgreSQL installs pinned pgvector 0.8.7.

The probe compares exact successful outputs, checks every table's text-wire row
multiset, restarts Squeal, and compares nextval for every restored sequence with
PostgreSQL. A second restart and allocation checks durable advancement. The row
comparison is repeated to ensure sequence operations leave the data unchanged.
Sequence operations retain independent durable publication inside transactions.

A fresh Squeal store also receives the complete original dump through psql with
ON_ERROR_STOP and verbose errors. This separate audit stops at the first error;
it does not remove unsupported statements or count selected imports as a full
restore. Extension objects, functions, views, indexes, added constraints, triggers
and actual Discourse startup remain separate gates.

Run from the repository root inside the Nix shell, after building Squeal and the
pinned pgvector reference:

```sh
python3 scripts/qualify-discourse-sequences.py \
  --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql \
  --manifest evidence/runs/20261203-discourse-restore/manifest.json \
  --output evidence/runs/20261216-sequence-restore/probe.json
```

The output must not already exist. Captured inputs and raw runs are local ignored
artifacts; committed milestone evidence records their hashes and observed results.

## Result

All 367 original setval statements match PostgreSQL. All 734 subsequent nextval
results match across two Squeal process restarts, covering both captured called
and not-yet-called positions. All 6,302 rows across 401 tables still match after
sequence advancement. No engine change was needed for this qualification.

The strict original dump stops at line 10, `SET statement_timeout = 0`, with
SQLSTATE 42704 (unrecognized configuration parameter). Later full-dump statements
are not qualified by this failed restore. The next gate is genuine restore-session
setting semantics, with unsupported values rejected explicitly.

Lint, 248 Rust tests, 22 Python tests and 92 specs pass. The broader engine suites
remain recorded in slice 011b39; they were not rerun for this probe-only change.
See [milestone evidence](../evidence/milestones/011b40-discourse-sequence-restore.json).
