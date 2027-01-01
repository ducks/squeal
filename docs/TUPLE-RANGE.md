# Multi-column range partitions

Slice 654 adds routing for RANGE keys with two to 32 text or integer
columns. An integer key may use a parenthesized int4 column plus a
signed int4 constant. Squeal stores each expression's offset separately
from the column name. It evaluates that expression with checked integer
addition and reports the evaluated key when no partition matches.

Each bound stores a typed tuple. Comparisons use column order, with an
inclusive lower endpoint and an exclusive upper endpoint. A difference
in an earlier field settles the comparison regardless of later fields.
MINVALUE and MAXVALUE extend through all remaining positions. A NULL
anywhere in the key routes to the default partition if one exists.

Parent routing, direct leaf writes and recovery all check the same
bounds. Adding a partition rejects overlapping ranges and rows already
in the default partition that would have to move. Parent scans visit
multi-column ranges and text LIST branches in bound order. A NULL-only
list partition follows the non-null bounds and the default comes last.
Ordinary inheritance keeps its existing traversal.

## Verification

Run from the repository root in the Nix shell with PostgreSQL 18.7 in
`.cache/core-reference`. The focused script is recorded in
[milestone 649](../evidence/milestones/649-plain-heap.json).

```sh
cargo build --bin squeal
python3 tests/tuple_range.py
for f in partition_keys partition_expression partition_tree partition_layout partition_options partition_lookup partition_truncate hash_partitions insert_paths insert_rules container_domains
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
```

The new suite matched PostgreSQL on all 45 observations in each WAL
layout, including restart. All 11 related suites passed. Lint passed
in the default shell and with Rust 1.86 using the command below.
Unit tests passed (512 Rust, six ignored, and 26 Python).

```sh
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

The broader SQL run matched 2,108 differential statements. All 205
storage tests passed across 22 suites. The SQL and storage runs started before the final refinements to missing-key details
and malformed-bound errors. The focused suites ran on the final build.

The unchanged upstream run passed test_setup. Counting added and
removed lines without diff headers, insert fell from 625 to 522 and
insert_conflict stayed at 521. Both still fail. The first insert
difference follows line 509 of the expected output, where creating
part_gg2 requires a third partition level. No full schedule rerun was
performed. The last verified file count remains 126 of 235.

## Limits

Multi-column ranges require ordinary leaves with matching physical
column order. The implementation supports typed integer bounds and
quoted text bounds under C ordering. It excludes arbitrary expressions,
custom operator classes and nested multi-column ranges. The existing
two-level nesting limit remains for scalar partitions.
