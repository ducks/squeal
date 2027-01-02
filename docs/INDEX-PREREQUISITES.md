# Indexed regression fixtures

The PostgreSQL 18.7 parallel schedule identifies test_setup and create_index
as the usual prerequisites. test_setup supplies onek, onek2, tenk1, tenk2,
the road hierarchy and the geometric and numeric fixtures. create_index
builds their btree, GiST and partial indexes and creates the temporary
relations used for its own checks.

The following files keep both dependencies explicit.

* select uses partial indexes on onek2. select_distinct and
  select_distinct_on use ordered scans over the indexed fixtures.
* btree_index creates its own bulk-loaded relations and uses tenk1.
* brin, brin_bloom and brin_multi build their own summaries using tenk1.
* limit checks ordered plans against onek and tenk1.

amutils retains the conservative closure. Its documented prerequisites
include geometry, create_index_spgist, hash_index and brin.

## Evidence

From nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
set -e
for name in select select_distinct select_distinct_on btree_index brin brin_bloom brin_multi limit; do
    bash scripts/index-prerequisites.sh reference "$name"
done
bash scripts/index-prerequisites.sh reference select select_distinct select_distinct_on btree_index brin brin_bloom brin_multi limit
cargo fmt && cargo test --bin squeal-regress && make lint
```

Every fresh reference cluster matched the three unchanged files,
and the combined reference run matched all ten. The script runs pg_regress
on the pinned SQL and expected files. All 13 runner tests passed, including
failed prerequisites and the complete closure. This is harness evidence.
Only a verified Squeal schedule with matching output from each prerequisite
can qualify a dependent file.
