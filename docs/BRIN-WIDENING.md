# Widening casts in BRIN comparisons

Multicolumn and explicitly typed minmax indexes now recognize a promoted
integer, a real widened to double precision and a bit string promoted to
unbounded bit varying. An indexed real retains its original stored value.
Comparison widens the endpoints to double precision so a probe just above
or below a real value cannot lose a match to rounding. Casts of literal
numeric and bit operands are evaluated using the regular scalar machinery.
Other expression keys fall back to ordinary planning.

For timestamp versus timestamptz the comparison depends on the session
timezone. The summary rejects all-null ranges and leaves other ranges to
the heap recheck. This slice leaves the legacy single-column integer path
unchanged. The differential test checks scan choice and the actual tuple
identifiers. Cast spelling in EXPLAIN can differ.

## Verification

In nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_widening.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin/' /tmp/brin655.sh >/tmp/brin712.sh
bash /tmp/brin712.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 101 observations, with the expected sequential
and bitmap plans. Lint passed. In pair-lB58Gl, test_setup passed and the
unchanged brin file emitted no comparison warnings. Two errors remain in
this focused run. The prerequisite create_index provides tenk1_unique1,
and the expression index requires a function key.
The binary suite passed 512 tests with 6 ignored.
