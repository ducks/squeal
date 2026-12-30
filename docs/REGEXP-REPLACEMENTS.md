# Regular expression captures and replacement arguments

The reverse endpoint scan records the boundaries of up to nine captures when
the replacement references them. Each state retains the longest reachable
match. Ties favor consuming a character or entering an optional group, then
the earlier alternative. Captured strings preserve their original case and
UTF-8 bytes.

Replacement text expands `\1` through `\9`, `\&` for the complete match and `\\`
for one literal backslash. Unmatched and missing captures contribute no text.
Other escaped characters retain the backslash, as does a trailing backslash.

The integer forms of regexp_replace accept a one-based character start,
an optional occurrence and optional flags. An occurrence of zero replaces
all matches. An explicit occurrence overrides the `g` flag. A fourth argument
of unknown type resolves to text flags, preserving the PostgreSQL cast hint
for numeric-looking flags. Matches are non-overlapping and an empty match
advances by one character. The search start leaves the original anchors intact.

Supported replacement patterns now include ASCII whitespace, exact atom
counts up to 255 and references to completed fixed-width groups separated
by fixed-width terms. A pattern backreference compares each character with
the character at its known distance earlier in the input. The `i` flag folds
ASCII letters. The `c` flag restores case-sensitive matching.

## Boundaries

Variable-width pattern references, lookaround, repeated groups,
named character classes, locale-dependent folding and most
non-default flags remain outside this subset. The [scalar regex searches](REGEXP-COUNT.md)
share the scan and extend it to alternatives within groups. Pattern size stays
capped at 4,096 bytes and input at 256 KiB.
The matcher limits counted expansion, charges the expanded terms
against 4,194,304 steps, and checks replacement scanning and output against
32 MiB limits. Calls with no numbered replacement references omit capture
storage. The two-argument substring scan also shares the endpoint machinery.

## Verification

Run from the repository root with the pinned PostgreSQL 18.7 installation.

~~~sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regexp_replacements.py && python3 tests/query_regex.py && python3 tests/optional_regex.py && python3 tests/substring_similar.py && python3 tests/search_fields.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
~~~

The new comparison matched 65 observations including all 20 original
regexp_replace statements from strings.sql lines 223–251. A generated
table covers 224 input and pattern pairs with global and second-occurrence
replacement. Other checks compare diagnostics, inferred parameter types,
prepared executions, column descriptions and rows. Native assertions also
check unsupported variable-width references and excessive pattern expansion.
The earlier replacement, optional group, substring and text-field comparisons
matched 18 observations, 513 pairs, 69 observations and 27 observations
respectively. This is partial script evidence. No whole-file pass is claimed.

Strict lint passed with Rust 1.86.0 and 1.99.1. The server unit binary
passed 477 tests with six ignored.
