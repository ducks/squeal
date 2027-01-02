# Partial integer index scans

Allow an integer bound to prove one alternative of a partial predicate. If the query has alternatives, each must imply the stored condition. Only plain single integer keys in default order enter this path. Binary search over stored positions supplies the heap visits.

The focused replay creates three partial indexes independently after test_setup and int8. It exercises unchanged select SQL and expectations without running the entire create_index prerequisite. Only a scheduled run counts toward the upstream total.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

The 21 comparisons matched per WAL layout. All seven suites, lint, test_setup and int8 passed. The focused select replay differed by 98 lines with the first mismatch now at line 743.

## Limits

The planner conservatively declines partial paths when implication is uncertain. Name range implication and eliding redundant predicates are separate work.
