# Cross-table INSERT rules

Slice 652 adds unconditional ON INSERT DO ALSO INSERT actions on ordinary
public tables. Each action stores the destination, explicit column paths,
NEW references and literals. The normal INSERT binder checks assignments
when creating the rule and validating the recovered catalog. A target
rename updates the stored reference. Dropping a referenced target alone
fails with SQLSTATE 2BP01.

The executor applies actions by rule name to the source rows appended
by the current statement. For each new row it expands the action's
VALUES list or SELECT projection. The source and destination writes
share a private catalog until every action succeeds. The original INSERT
supplies the command count and RETURNING rows. COPY FROM bypasses rules.

The pg_rewrite catalog assigns each additional action a separate slot.
Existing view and single-event rule IDs keep their original encoding.
The pretty form of pg_get_ruledef renders the stored paths, literals
and NEW references for psql.

## Verification

Run in the Nix shell with the PostgreSQL 18.7 reference build. The
unchanged focused script comes from [milestone 649](../evidence/milestones/649-plain-heap.json).

```sh
cargo build --bin squeal
python3 tests/insert_rules.py
python3 tests/write_rules.py
python3 tests/insert_paths.py
python3 tests/expression_plans.py
make lint
RUST_MIN_STACK=8388608 make test
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
```

All 38 rule observations matched PostgreSQL with both append and
preallocated WAL. These cover repeated NEW rows, rule ordering, a
destination constraint failure, rollback, target rename, permissions,
restart and pg_get_ruledef. Native checks reject cycles and temporary
destination shadowing. The 24 existing write rule checks, 25 nested path
observations per layout and view description comparisons also passed.

The unchanged test_setup passed. The complete insert and insert_conflict
files still fail. Counting added and removed lines from diff -U0 without
file headers, insert fell from 737 to 725 and insert_conflict stayed at
521. The first insert mismatch is now the domain with a CHECK on an array
element. This focused run adds no pass to the last 126/235 baseline.

## Limits

Each source supports up to four such rules. Each has one INSERT action
with up to 32 VALUES rows or a simple SELECT list. Inputs must include
a NEW column and may include integer and text literals. Target subscripts
must be integer constants. Conditions, chains, triggers on either table,
temporary targets, ON CONFLICT and execution under a switched role are
outside this subset. Rule creation under a non-superuser role requires
ownership of both tables. The implementation reads inserted values from
the staged source rows. Volatile expressions and sequence defaults can
differ from PostgreSQL's query rewriting.
