# Parameterized GiST distance scans

A dependent scalar query can compute its nearest region to a point
supplied by outer columns. The planner resolves an ordinary polygon
or circle GiST key once. The executor evaluates the point against the
current parameters on each scan and uses the resulting distances to
visit candidates. A null target gives every row an equal null distance.

EXPLAIN covers one generate_series input, one scalar subplan with a
limit and typed coordinate projections, and a simple inner table.
Additional nested subplans and arbitrary outer expressions are outside
this scope.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/scalar_order.py
python3 tests/gist_regions.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched PostgreSQL 18.7 on 19 ordered scalar and 24
region observations each. Lint passed and 516 unit tests passed with
six ignored. On the temporary 787 and 788 integration plus this change,
the unchanged create_index output matched through the correlated GiST
query. The first difference in pair-NA5XeZ was the next point bitmap
plan. The full test still differs.

For that focused comparison use the runner in [BRIN integers](BRIN-INTEGERS.md).

```sh
sed 's/test_setup brin brin_bloom brin_multi/test_setup create_index/' /tmp/brin655.sh >/tmp/create789.sh
bash /tmp/create789.sh target/debug/squeal
diff -u .cache/core-reference/postgresql-18.7/src/test/regress/expected/create_index.out evidence/runs/pair-NA5XeZ/results/create_index.out
```
