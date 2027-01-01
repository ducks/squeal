# Anonymous block scan settings

Slice 683 supports SET enable_seqscan and SET enable_bitmapscan in
anonymous read blocks. The ordinary SQL parser and settings state
validate the value and maintain transaction scope. Dynamic queries use
the refreshed scan preferences on every iteration. A successful block
publishes its staged settings, while an error drops them.

## Verification

Run inside nix-shell with the pinned PostgreSQL installation.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/dynamic_select.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

All 24 comparisons matched on each WAL layout, including the notices from
two dynamic EXPLAIN loops with different scan preferences. The tests
also compare SHOW after successful blocks, rollback and invalid settings.

Lint passed. The server suite passed 503 tests with six ignored.

## Limits

Other settings and dynamic SET statements are outside this change.
The BRIN blocks also require costed EXPLAIN on heap aggregates and
lateral unnest with ordinality.
