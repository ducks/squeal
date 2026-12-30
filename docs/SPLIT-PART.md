# Character positions and delimited fields

Slice 494 registers `strpos(text, text)` and `split_part(text, text, int4)`
with their PostgreSQL 18.7 procedure identities and argument types.
The text POSITION implementation also serves strpos. It counts Unicode
characters from one and returns zero for a missing substring.

For split_part, positive field numbers count from one. Negative numbers
count back from the last field. Separators are matched from left to right
in either case. For example, splitting `aaaaa` on `aa` leaves `a` in the
last field. A reverse scan would give a different result. Field selection
uses at most two forward scans and retains no list of fields. The count
uses checked subtraction even for the most negative int4. An empty
separator leaves the input as one field. Missing fields return empty
text and a zero index raises SQLSTATE 22023. Both calls propagate nulls.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/split_part.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/bytea_position.py && python3 tests/substring_similar.py && python3 tests/builtin_signatures.py && python3 tests/euc_kr.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal inventory_functions_execute_and_keep_distinct_identities'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The 57 PostgreSQL comparisons passed, including all 22 original
split_part and strpos statements in strings.sql. The remaining checks
exercise empty and overlapping separators, multibyte characters, table
values, nulls, int4 extremes, catalog identities and inferred binary
parameters. Observations include result metadata, row bytes, error
fields and inferred parameter OIDs.

The adjacent suites passed 808 POSITION comparisons, 69 substring and
pattern comparisons, five procedure signature checks and 39 encoding
checks plus all 8,836 EUC_KR byte pairs. Strict lint passed on Rust
1.86.0 and 1.99.1.
The built-in function inventory unit test passed.

## Remaining limits

Matching uses literal UTF-8 text under supported deterministic collations.
Nondeterministic ICU substring matching and arbitrary implicit coercions
remain outside this slice. This is focused evidence for part of strings.sql.
