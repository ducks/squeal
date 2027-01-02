# Multiple disjoint intervals per BRIN range

Slice 729 adds all 19 minmax-multi operator classes from PostgreSQL 18.7.
Each non-null input starts as a point interval unless a retained interval
already contains it. At the configured endpoint budget the index merges
two adjacent intervals. This can add false positives. Each returned tuple
is checked against the original filter. Null presence is tracked separately
and desummarized groups remain candidates until resummarized.

The option values_per_range accepts 8 through 256, defaulting to 32. A
point reserves two endpoints in Squeal, so odd limits round down to an
even usable budget. Distances for dates, timestamps and intervals avoid
signed overflow. Classes without a scalar gap metric merge the first
adjacent pair, which can retain fewer gaps than PostgreSQL. The on-disk
format and interval packing strategy differ from PostgreSQL.

## Verification

In nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal -j2
python3 tests/brin_multi.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin_multi/' /tmp/brin655.sh >/tmp/brin729.sh
bash /tmp/brin729.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint and 42 comparisons per WAL layout passed. Two negative integer
plans are checked for bitmap index selection because cast spelling
differs. Both corresponding query results are compared in full. A
unit test checks that compaction preserves the gap between two distant
clusters. The unchanged run pair-Cyc4cc passed test_setup. The brin_multi
file still differs on the create_index prerequisite, comparisons requiring
the widening support in 714 and analyzed BRIN plans.
The binary suite passed 513 tests with 6 ignored.
