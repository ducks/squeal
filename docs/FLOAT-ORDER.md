# In-memory tie ordering

Squeal uses a three-way partition sort for materialized ORDER BY plans
with multiple floating-point keys or a single inet key. Bound types
select the algorithm even when the first key is NULL. The comparator
still applies the direction of each key and PostgreSQL's ordering for
NULL and NaN. Ties share a middle partition. Inputs longer than 40 rows
use the median of three sample medians. Recursing on the smaller side
and iterating on the larger bounds stack depth logarithmically.

Run from the repository root in the Nix shell with PostgreSQL 18.7 built.

```sh
cargo build --bin squeal
python3 tests/float_order.py
python3 tests/inet_indexes.py
python3 tests/circle_predicates.py
make lint
```

All 89 sort observations, 54 network index observations and 50 circle
observations matched. Sort coverage includes input sizes around 7 and 40,
up to 250 rows, ordered and reversed runs, duplicate keys, leading NULLs,
NaN, infinities and signed zero. Lint passed.

The [geometry diagnostic](GEOMETRY-OPERATORS.md) in run `pair-pBX5Fs`
passed setup and all seven shape prerequisites. The circle distance
section, expected lines 4273 through 4342, matched exactly including
the ties on lines 4311 and 4324. This branch still fails geometry on
other segment and shape operations and adds no whole-file pass.

SQL leaves fully tied rows unordered. For a guaranteed order, include
a unique final key. Other key combinations, index scans, top-N plans
and disk-based sorts are outside this comparison.
