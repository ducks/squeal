# Date offsets and network assignment

Slice 668 supports adding integer or smallint days to a date in either
order and subtracting days from dates. Evaluation uses a widened day
count and rejects finite results outside PostgreSQL's supported range.
Infinities are stable and NULL inputs yield NULL. Assigning an inet
value to a cidr column strips the host bits using the original mask.
The reverse conversion preserves the prefix. Both use the same typed
network operations as explicit inet and cidr calls.

## Verification

Inside nix-shell use the pinned 18.7 tools and the
[focused script](BRIN-INTEGERS.md) from slice 655.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_inputs.py
bash /tmp/brin655.sh target/debug/squeal
sed 's/test_setup brin brin_bloom brin_multi/test_setup date inet/' /tmp/brin655.sh > /tmp/date668.sh
bash /tmp/date668.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed and 504 server unit tests passed, with six ignored.
All 19 differential observations matched PostgreSQL under both WAL
layouts. Unchanged test_setup, date and inet passed. The same focused
changed-line measurement as slice 663 dropped from 109 to 99 in brin,
20 to 12 in brin_bloom, and 185 to 166 in brin_multi. All three still
fail. The wide INSERT SELECT data now reaches the Bloom index.

## Remaining gaps

The focused run skips create_index, which creates tenk1_unique1.
The BRIN files also require unnamed CHECK constraints and procedural
loops. With the data loaded, an UPDATE leaves new unsummarized ranges
because Squeal appends replacements on later heap pages. The resulting
brin_summarize_new_values count differs from PostgreSQL. This slice
does not extend day arithmetic to bigint offsets.
