# Integrated index comparisons

These focused PostgreSQL 18.7 runs used the native Squeal executable
and unchanged pg_regress fixtures. The prerequisite create_index
installs keys used by the BRIN and B-tree comparisons. Its own output
still differs. Each target's result stands on its own and the qualified
schedule total comes from separate full runs.

## BRIN

Temporary integration commit 715d00d6 produced run pair-Cyad7w.
test_setup and each of brin, brin_bloom and brin_multi passed.
Independent byte comparisons against the three pinned expected files
also succeeded. The run does not establish a PostgreSQL physical
page layout or concurrency semantics.

## B-tree

Temporary integration commit e0b72773 produced run pair-kJFVvt.
test_setup passed. Two EXPLAIN rows in btree_index differed.
Both moved a scalar range behind a composite row comparison.
Slice 786 preserves input order for these restrictions.
Commit d341be1e produced run pair-RTGNhN. test_setup and btree_index
passed, including a byte comparison of btree_index. The preliminary
create_index still differs. The documentation changes pass make lint.

## Reproduction

Inside nix-shell, save the focused runner from [BRIN
integers](BRIN-INTEGERS.md) as /tmp/brin655.sh. Run the following
commands in a clean checkout of the corresponding commit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
sed 's/test_setup brin brin_bloom brin_multi/test_setup create_index brin brin_bloom brin_multi/' /tmp/brin655.sh >/tmp/brin732.sh
sed 's/test_setup brin brin_bloom brin_multi/test_setup create_index btree_index/' /tmp/brin655.sh >/tmp/btree759.sh
bash /tmp/brin732.sh target/debug/squeal
bash /tmp/btree759.sh target/debug/squeal
make lint
```

The runner prints a new output directory. Compare the expected and
actual target files using the corresponding directory for each group.

```sh
src=.cache/core-reference/postgresql-18.7/src/test/regress
for t in brin brin_bloom brin_multi; do
    cmp "$src/expected/$t.out" "evidence/runs/pair-Cyad7w/results/$t.out"
done
cmp "$src/expected/btree_index.out" evidence/runs/pair-RTGNhN/results/btree_index.out
```
