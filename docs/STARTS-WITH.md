# Text prefix predicates and SP-GiST

Slice 1151 checks text prefixes and uses an indexed ^@ condition for a
constant prefix over a partitioned text index. The original function
remains a filter for index-only and bitmap scans. All 16 PostgreSQL
observations matched, including Unicode, an empty prefix, NULLs and
both EXPLAIN plans. Dynamic prefixes retain expression evaluation.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/starts_with.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
