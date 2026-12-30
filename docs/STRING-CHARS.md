# Character functions and concatenation

Slice 497 adds ascii, unistr, translate and the two- and three-argument
forms of lpad and rpad. They are strict functions with registered procedure
identities. The concatenation operator converts fixed-width character
strings to text, removing their trailing blanks.

The Unicode decoder now handles both SQL Unicode literals and unistr.
The latter accepts four hex digits after a backslash, six after a plus,
or four or eight after a lowercase or uppercase u respectively.
Consecutive high and low surrogate escapes form one character. The
function reports invalid code points separately from malformed escapes
and invalid surrogate pairs. SQL Unicode literals retain their original
syntax and error locations.

Padding lengths count Unicode scalar values. Shortening keeps the left
prefix. Translation takes the first mapping for a repeated character
and deletes source characters without a corresponding replacement.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/string_chars.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/unicode_sql.py && python3 tests/sql_character.py && python3 tests/split_part.py && python3 tests/builtin_signatures.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal inventory_functions_execute_and_keep_distinct_identities'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The 68 observations matched PostgreSQL 18.7, including 31 original
strings.sql statements, procedure metadata, malformed Unicode input,
table rows, inferred parameter types and binary parameters and results.
The comparison includes column descriptions, returned bytes and error
fields. Related suites passed 34 Unicode, 32 fixed character, 57 text
position and field selection, and five procedure signature checks.
Strict lint passed on Rust 1.86.0 and 1.99.1. The built-in function inventory unit test passed.

## Remaining limits

Squeal limits padding and translation output to one MiB. Translation
admits up to 65,536 distinct source characters. Four separate native
checks exercise these limits, with no PostgreSQL parity credit.
General implicit cast resolution and the rest of strings.sql remain
outside this slice.
