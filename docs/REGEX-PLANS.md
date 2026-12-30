# Regex prefix scans

Slice 508 builds an ascending index of routine names as part of each generated
pg_proc snapshot. It models the leading key of pg_proc_proname_args_nsp_index.
Routine catalog invalidation rebuilds the positions with the next snapshot.
Argument and namespace ordering, uniqueness and complete system index metadata
are outside this slice.

For a single case-sensitive regex filter on a directly indexed name or text
column, the planner extracts an obligatory sequence of literal characters
after a start anchor. It stops at an optional or ambiguous transition.
A fixed run ending at an end anchor gives an equality key. Otherwise the
scan seeks the first candidate and stops at the next prefix in UTF-8 order.
The full predicate checks each candidate in both cases. Unanchored patterns,
top-level alternatives and patterns without a proven prefix keep the filter
without a regex index bound.

This path requires a default ascending, non-partial key. Bitmap plans, full
cost estimation, locale-aware prefix extraction and expression indexes are
outside its scope. The advanced matcher retains the limits in
[regex compatibility](REGEX-COMPAT.md).

## Checks

The pinned psql client ran the unchanged PostgreSQL 18.7 regex.sql against
Squeal and produced exactly the bytes of expected/regex.out. The focused
comparison also matched 142 observations against a separate PostgreSQL
instance, including all nine plans, dynamically added and dropped functions,
escaped punctuation, Unicode text keys, duplicate values, NULLs, and patterns
requiring rechecks. This isolated check does not update the upstream
schedule count.

Strict lint passed on Rust 1.99.1 and 1.86.0. The server suite passed
480 tests with six ignored.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regex_compat.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
```
