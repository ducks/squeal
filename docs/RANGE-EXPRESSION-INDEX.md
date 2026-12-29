# SP-GiST integer range expression keys

Slice 423 supports a single `int4range(x, x + n)` SP-GiST key over an integer
column and a nonnegative integer literal. Index creation and query planning
use the same bound-expression check. The durable definition stores the
column position and offset. Matching scans use the existing endpoint
partition, fetch the original rows and recheck the predicate. An expression
key cannot replace its input column for index-only scans.

A NULL input constructs an unbounded range. A zero offset constructs an
empty range on finite input. Integer overflow fails before publication on
index creation, insert or update. Recovery validates the key definition
and rebuilds the derived partition. The generated name, index definition,
key attribute, zero expression slot in `indkey`, and operator class are
exposed via existing catalogs.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'make lint && cargo build --bin squeal && python3 tests/range_expression_index.py && python3 tests/gist_ranges.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal engine::gist::range'
```

The live comparison includes the eight statements in the element and
expression index block of PostgreSQL 18.7's `rangetypes.sql`. It checks
the aggregate plan, counts and original row values across different
offsets, including a predicate without a matching index. It exercises
failed and successful writes, updates, deletes, concurrent definitions
on one column, index removal and restart. The unit probe inspects partition
candidates directly and checks rejection of a different upper column.

Strict lint and both range pruning unit tests passed. All 127 live comparisons
matched PostgreSQL on each recovery path (checkpoint and WAL), along with
695 existing integer range index observations.

Other constructor shapes, arbitrary SP-GiST expressions, included columns
on expression keys and pretty output for a whole expression index remain
unsupported. These probes do not qualify a full regression file.
