# INSERT target aliases

An explicit AS alias names the existing row in ON CONFLICT DO UPDATE.
EXCLUDED names the proposed row. Both are visible to the right side of
SET assignments and to WHERE. A target alias hides the original table
name, and using that name reports the alias hint. If both relations are
named excluded, PostgreSQL reports an ambiguous table reference. Give
the target another alias to disambiguate them.

```sql
CREATE TABLE stock(id int PRIMARY KEY, qty int);
INSERT INTO stock VALUES (1, 5);
INSERT INTO stock AS s VALUES (1, 2)
ON CONFLICT (id) DO UPDATE SET qty = s.qty + excluded.qty
RETURNING s.*;
```

The second INSERT returns the updated row (1, 7). Qualified RETURNING
supports a target column or all target columns.

## Scope

The comparison covers direct SQL on a single table and single-row
conflict updates. Prepared ON CONFLICT, expression index inference,
general RETURNING expressions and qualified assignment destinations
remain outside this slice. This comparison gives no full-file credit for
the upstream insert_conflict test.

## Validation

Run in the repository Nix shell with the pinned PostgreSQL 18.7 reference.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/conflict_alias.py
python3 tests/row_mutations.py
make lint
```

All 23 observations matched PostgreSQL, including command tags, rows,
error codes, cursor positions, hints and rollback. The existing UPDATE
and DELETE restart checks passed under append and preallocated WAL at
checkpoint intervals 1 and 1000. Lint passed.

## Batch integration

Slice 647 extended the same command to 28 matching observations. It adds
aliased multi-row updates with reordered columns, repeated update errors,
unequal VALUES widths and targeted DO NOTHING with qualified RETURNING.
See [the integrated schedule](COMPATIBILITY-REPORTING.md).
