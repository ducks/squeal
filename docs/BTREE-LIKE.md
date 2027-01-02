# Prefix scans for LIKE and ILIKE

An ascending name key can supply LIKE or ILIKE candidates in byte
order. Escaped wildcards contribute to the prefix. ILIKE stops at the
first letter or non-ASCII character. An empty prefix can still support
an ordered scan with the original predicate. Bitmap scans need a useful
bound and visit matching heap positions in physical order.

C-collated text indexed with bpchar_ops supports bitmap probes when
the compared expression casts that text to bpchar. The scan trims
trailing blanks only for its index comparison. Every candidate still
passes through the original pattern predicate. Prefixes ending in
spaces fall back to general filtering. Locale-specific ordering,
cost-based planning and arbitrary expression keys are outside this
slice. Catalog matches depend on separately registered procedures.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_like.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 51 PostgreSQL observations including plans,
escaped patterns, blank padding, ordering and restart.
Lint and 512 unit tests passed with six ignored.
