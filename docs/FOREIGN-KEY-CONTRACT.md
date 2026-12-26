# Foreign keys in the Discourse capture

This reference slice inventories the captured SQL and records PostgreSQL
18.7 behavior. The probes run synthetic SQL against an isolated server. The
dump is read only for inventory. Squeal receives zero compatibility or
upstream test credit.

## Workload

The capture contains 32 named, single-column foreign keys on 18 child tables
referencing 19 parent tables. Each target is a single-column primary key.
The first statement starts at line 38379, after trigger attachment. It adds
`user_profiles.profile_background_upload_id` referencing `uploads.id`
through `ALTER TABLE ONLY public.user_profiles ADD CONSTRAINT`.

| Child type | Parent type | Constraints |
| --- | --- | ---: |
| integer | integer | 5 |
| bigint | bigint | 16 |
| bigint | integer | 11 |

Sixteen declarations omit ON DELETE and use the default NO ACTION. Thirteen
use CASCADE and three use SET NULL. All omit ON UPDATE, MATCH and deferral
options. The inventory rejects unfamiliar foreign-key forms, missing parent
primary keys and unknown column types. It targets this plain pg_dump layout.

## Reference observations

The probes check SQLSTATE, the diagnostic constraint name on violations,
and the rows remaining after writes and rollback.

- Adding the foreign key failed with `42830` when the parent had no key or
  only an ordinary index and a partial unique index. A full unique index
  worked, as did a primary key. An incompatible text child failed with
  `42804` against an integer parent.
- ADD validated existing rows immediately. An orphan caused `23503`. An
  additional orphan could still be inserted after the failed ADD, and removing
  both orphans allowed the same named constraint to be added successfully.
- An integer parent accepted a bigint reference to an existing value.
  Referencing 2147483648 yielded `23503`. A NULL child bypassed the lookup.
  Multi-row INSERT and one-byte-fragmented COPY each rejected an orphan and
  left no valid prefix behind.
- A child can reference a parent just inserted in the transaction. A later
  violation yielded `23503`, then `25P02` for the next query. Rollback
  removed both inserts. Rolling back DROP CONSTRAINT restored enforcement.
- Dropping the referenced table, primary key or supporting unique index
  failed with `2BP01`. Removing the child constraint released the index.
  Dropping the child table released the parent.
- NO ACTION rejected deletion of a referenced row with `23503`. SET NULL
  cleared both matching references. CASCADE removed both matching children.
  Existing NULL references survived. Rollback restored the prior rows for
  both actions, and an autocommitted CASCADE persisted for the next query.

## Reproduction

Run in the project Nix shell with the pinned reference installation available.
The optional dump argument enables the inventory. The reference probes also
run without the capture.

```sh
make check
python3 -m unittest discover -s tests -p test_specs.py
mkdir -p evidence/runs/20261225-foreign-key-contract
python3 tests/foreign_key_reference.py \
  --dump /home/ducks/dev/squeal/evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql \
  > evidence/runs/20261225-foreign-key-contract/reference.json
```

The run passed all 62 wire conversations including the server version check,
all six spec tests and `make check`. The JSON retains the pin, inventory,
SQL, COPY payloads and raw events. The input SHA-256 was
`caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688`.

## Native work remaining

The current native restore stops earlier in index DDL. Foreign keys still
need identity-bound catalog metadata, validation against imported rows,
typed parent lookup, INSERT and COPY enforcement, parent-side updates and
deletes, transactional dependencies and recovery validation. Composite keys,
deferred checks, concurrent writers and crash recovery are outside these
reference probes. The full dump was not replayed in this slice.
