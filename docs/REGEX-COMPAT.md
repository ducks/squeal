# Constraints, repeated captures and backreferences

Slice 503 adds a bounded interpreter for expressions outside the iterative
matcher’s grammar. It shares the existing bracket parser, character tests and
capture offsets. It handles positive and negative lookahead and lookbehind,
nested group iteration, references to participating captures, word boundaries,
and greedy or shortest-match preferences. Lookaround groups do not capture.
Backreferences inside lookaround fail with SQLSTATE 2201B.

Each candidate path tracks the current character position and group spans.
A repetition stops exploring previously reached states after the minimum
count is satisfied. This permits empty groups without an infinite loop.
The search tracks rejected empty candidates for absent nullable backreferences,
following the final search-window behavior of PostgreSQL's cfindloop.
The winning spans are converted to UTF-8 byte offsets for the existing scalar,
set-returning, substring and replacement functions.

## Validation

The new comparison matched 107 observations against PostgreSQL 18.7.
It executes all 96 non-EXPLAIN statements from the pinned regex.sql plus
11 additional expressions, comparing successful column names and type OIDs,
rows, SQLSTATEs, messages, details, hints, positions and contexts. Two
Squeal-only checks hit work and depth bounds and verify continued service.
The related suites matched 98 scalar search, 66 replacement, 74 capture and
split, 69 substring and SQL pattern, and 27 search field observations. Prior
rejection tests for variable-width backreferences and nested anchors now
compare those expressions against PostgreSQL. Both strict lint runs passed
with Rust 1.99.1 and 1.86.0.
The server unit suite passed 480 tests with six ignored.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regex_compat.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/regexp_count.py && python3 tests/regexp_replacements.py && python3 tests/regexp_matches.py && python3 tests/substring_similar.py && python3 tests/search_fields.py'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
```

## Limits

The advanced path allows 24 nested groups, 12 capture slots, 256 KiB input,
4 KiB pattern and 65,536 work units per scan. It can reject costly expressions
that PostgreSQL accepts. Operator patterns beyond the pattern limit report
the PostgreSQL complexity diagnostic. General locale-dependent classes,
unequal repetition bounds, multi-digit references and full PostgreSQL
submatch priority in ambiguous expressions remain gaps. The nine pg_proc
EXPLAIN statements are separate planner work. This differential probe gives
no complete upstream file credit.
