# GiST and SP-GiST integer range scans

A canonical int4range maps to a point with lower and upper coordinates.
All int4 values fit exactly in binary64. Missing bounds use negative or
positive infinity. Empty uses the reversed pair so it falls inside every
subset query. SQL NULL keys are omitted from both trees.

GiST packs these points into the existing R-tree. SP-GiST partitions them
by endpoint. A search window prunes disjoint subtrees, and the original
predicate checks the candidates for strict edges, adjacency and gaps in
multirange arguments. For a single-column table, an SP-GiST index-only
scan reconstructs canonical bounds directly from the stored coordinates.

Both methods use snapshot-local trees. Writes invalidate the derived
structure. The next lookup rebuilds from the new snapshot. Only index
definitions persist across restart.

## Validation

Run with the pinned PostgreSQL 18.7 reference installed in `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/gist_ranges.py && python3 tests/gist_include.py && python3 tests/polygon_operators.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 695 range observations matched, including prepared scans, plain and
bitmap scans, sequential comparisons, catalog definitions, mutation, bulk
build, EXPLAIN and restart. All 20 covering GiST and 73 polygon observations
matched. The pruning test checks that a point lookup visits at most 16 of
1,024 slots and returns the two matching rows on both methods.

Rust 1.86 lint passed. The unit run passed 478 Rust tests with six ignored
and all 26 Python tests.

## Limits

Only a plain int4range column is supported as a range index key. The
indexed column must be on the left of the scan predicate. Other range
subtypes, expression keys, INCLUDE payloads and multicolumn exclusions
remain outside this slice. The upstream rangetypes file still fails.
