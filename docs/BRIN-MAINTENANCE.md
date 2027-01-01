# BRIN range maintenance

Slice 660 adds standalone SELECT calls to brin_summarize_new_values,
brin_summarize_range and brin_desummarize_range. Lookup resolves actual
regclass identities, including temporary indexes. Integer block numbers
map to groups using each index's pages_per_range. The all-ranges sentinel
4294967295 applies only to summarization.

An index build covers the existing rows and initializes its first range.
New groups from appends start pending. Squeal computes minmax bounds as
a cache on write but always rechecks every row in pending groups.
Desummarization removes a group from pruning. A summarization call enables
pruning on affected groups and returns the number newly enabled. VACUUM
only enables completed groups. Repeated operations are idempotent.
Updates and deletes retain pending flags in surviving ranges, and recovery
validates the underlying bounds independently of each flag.

## Verification

Inside nix-shell, using the source and tools pinned in upstream.toml,
run these commands with the focused script from
[BRIN integer checks](BRIN-INTEGERS.md).

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make test-brin
bash /tmp/brin655.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal brin
```

Lint and all three BRIN unit tests passed.
All 51 maintenance and 47 integer comparisons per WAL layout matched
PostgreSQL, including restart and DML. The 30 existing timestamp checks
also passed. In the unchanged focused regression test_setup still passes.
Using the same changed-line counts as slice 655, brin fell from 121 to
111, brin_bloom from 96 to 82, and brin_multi from 233 to 219.
All three BRIN files still fail.

## Limits

This supports simple-query standalone calls with literal arguments on
page-based indexes. The legacy timestamp row groups have no page mapping.
Squeal tracks maintenance state in its transactional catalog. It does
not emulate nontransactional PostgreSQL page effects on rollback or keep
summaries for empty ranges left by deletions. Operator classes, wide test
data generation and anonymous procedural loops still block the full files.
The focused run also lacks the tenk1_unique1 index made by create_index.
