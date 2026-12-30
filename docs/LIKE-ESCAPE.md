# Explicit LIKE escapes and binary patterns

Slice 496 routes LIKE and ILIKE ESCAPE through the same conversion as the
SQL function `like_escape(pattern, escape)`. Pattern and escape expressions
can depend on a row or a bound parameter. NULL propagates. An empty escape
disables quoting, so any backslash in the pattern matches a literal backslash.
A nonempty escape must be one character for text or one byte for bytea.
Conversion precedes ASCII case folding for ILIKE. This preserves the case of
the escape marker while deciding which characters are quoted.

The matcher advances by Unicode scalar value for text and by one byte for
bytea, including NUL and non-UTF-8 bytes. The existing 4,194,304-step limit
on suffix retries remains in place. Explicit escape conversion can double the
pattern length and rejects output over 32 MiB. A trailing escape is left for
the matcher to diagnose if the search reaches it.

## Focused evidence

The live probe compared 135 observations per Squeal storage layout against
PostgreSQL 18.7 using append WAL and preallocated WAL with checkpoint
interval 1. These include all 70 statements from lines 415–538 of the
unchanged `strings.sql`, including the scans of text and bytea primary keys.
Additional checks cover dynamic and multibyte escapes, empty and NULL
escapes, escaped backslashes, invalid patterns and binary prepared parameters.
The probe compares result rows, success metadata, SQLSTATEs, invalid escape
messages and hints, and protocol frames. The existing partial unique index
checks still cover COPY, insertion and restart.
The separate search suite matched all 27 text and field observations.
Strict lint passed on Rust 1.99.1 and 1.86.0. The server unit suite passed
480 tests with six ignored.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/text_like.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/search_fields.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
```

## Limits

ILIKE retains C-locale ASCII folding. PostgreSQL rejects bytea ILIKE and
the probe verifies SQLSTATE 42883 for that combination. The partial index
predicate whitelist still excludes explicit escape calls. This slice adds
no new index access paths or quantified pattern predicates. The differential
results give no whole-file credit for `strings.sql`.
