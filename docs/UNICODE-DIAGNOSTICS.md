# Unicode error diagnostics

Slice 510 covers the last two unchanged SELECT statements in the PostgreSQL
18.7 encoding.sql file. The comparison checks severity, SQLSTATE, primary
message, cursor position, detail, hint and context. Additional cases vary
identifier spelling, ties and qualification as well as byte boundaries for
one- through four-byte UTF-8 characters in JSON tokens.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/unicode_diagnostics.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/query_errors.py && python3 tests/json_encoding.py && python3 tests/sql_differential.py --json-only && python3 tests/sql_differential.py --jsonb-only'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 81 error observations matched, including the two pinned statements.
The adjacent tests matched 13 query errors, 55 JSON encoding observations,
62 JSON and 44 JSONB differential statements and their protocol and persistent
script checks. The malformed-input checks in those adjacent suites only claim
the fields they examine. Strict lint passed on both toolchains.

Scope is visible columns with known relation names, including aliases.
Suggestions spanning misspelled relation names or outer query levels are
outside this slice. Additional four-byte identifier tests use quoted names.
An unquoted emoji in an identifier still reaches the tokenizer's unsupported
syntax path before column binding. JSON context covers invalid tokens and existing Unicode
escape errors. This check does not establish general JSON diagnostic parity,
whole-file compatibility, or a durable storage result.
