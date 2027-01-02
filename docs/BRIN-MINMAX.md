# Typed minimum and maximum page summaries

Slice 711 adds minmax summaries for BRIN indexes with multiple ordered
columns and for types outside the existing single-key integer and
timestamp paths. Each heap range stores the low and high non-null
value of each key and whether a NULL occurred. Ordered and equality
comparisons prune disjoint ranges, and nullness checks can rule out
ranges with no matching values. Pending ranges always reach the heap,
where the full filter is evaluated.

The operator class catalog uses the pinned pg_opclass OIDs. A
fixed-width character key uses its trailing-space-insensitive value.
The inet minmax class handles a CIDR key through its corresponding
network value. The directory budget includes variable-width extremes,
and recovery reconstructs them from the heap for validation.

## Verification

Inside nix-shell with the pinned PostgreSQL installation, use the
[focused runner](BRIN-INTEGERS.md).

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_minmax.py
bash /tmp/brin655.sh target/debug/squeal
make lint
make test-brin
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

In the unchanged focused run pair-cukLdg, test_setup passed. The
long text test in brin now creates and uses a two-column BRIN index
after deletion, vacuum and reinsertion. The three BRIN files still
fail. The main brin index also requires inclusion operator classes, and
this branch predates the independent Bloom coercion work.

Lint and the BRIN suite passed, including 61 minmax comparisons per WAL
layout. The server suite passed 507 tests with six ignored and one
known failure on the snapshot budget tracked in slice 715. Internal
tests verify pruning and rejection of corrupt summaries.

## Limits

The ordered summaries currently require all keys in the index to
use minmax. The implementation does not combine Bloom and minmax keys.
It stores full values subject to memory limits. There is no physical
BRIN page format or external index toast storage.
