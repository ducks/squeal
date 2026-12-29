# SQL string continuation and Unicode quoting

The scanner continues a single-quoted literal only when a bare opening quote
follows SQL whitespace containing a newline. Line comments are allowed in that
gap. Block comments stop continuation. Carriage return and line feed both end
line comments. The first fragment determines how the remaining text is read.
For example, the UTF-8 bytes of a single character can span several fragments
in an E-string.

Unicode literals and quoted identifiers use the default backslash or a
single-byte character supplied by UESCAPE. Decoding follows quote handling
and continuation, which allows a surrogate pair to span fragments. Identifiers
and dollar quotes cannot themselves be continued. Empty quoted identifiers and
invalid escape characters produce syntax errors.

## Verification

Run from the repository root with the pinned PostgreSQL 18.7 reference installed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/string_continuation.py && python3 tests/escape_strings.py && python3 tests/unicode_sql.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal parser::escape'
TMPDIR=/tmp nix-shell --run 'make lint'
```

The live comparisons matched 64 observations for continuation and identifiers,
42 for E-strings and 34 for Unicode. The new comparison runs the first 28
statements from the pinned `strings.sql` individually, then probes boundaries
including split UTF-8 bytes, escaped quotes, Unicode column names, invalid
escape clauses and multiple statements in one message. It compares returned
rows, column names, type OIDs, type modifiers, SQLSTATE, message, detail, hint
and error position. Both simple and extended query protocols are exercised.

Strict lint and all four scanner unit tests passed. Running the resulting unit binary directly
with `RUST_MIN_STACK=8388608 target/debug/deps/squeal-63e713cb98c24772` also
passed 474 tests with six ignored. The executable suffix depends on the build.

This is differential and unit evidence only. The engine still explicitly rejects
`standard_conforming_strings=off`. Legacy backslash interpretation, identifier
truncation notices, and the rest of the upstream script are outside this check.
No change to the full upstream pass count is claimed.
