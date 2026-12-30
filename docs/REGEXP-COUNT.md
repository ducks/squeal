# Scalar regular expression searches

Squeal supports the PostgreSQL 18.7 overloads of regexp_count, regexp_like,
regexp_instr and regexp_substr for the bounded pattern language described
in [Regular expression captures](REGEXP-REPLACEMENTS.md). The four functions
propagate NULL arguments. Start positions, occurrence numbers and returned
positions count Unicode characters from one. A positive endoption requests
the position after the match and must equal one.

The shared reverse scan computes the longest match at each possible start.
An iterator then chooses non-overlapping matches in order. It visits each
character boundary once, including the end, so empty matches advance and a
later start leaves anchors relative to the original input. Group alternatives
compile to forward branches with a shared continuation. The scanner stores
only the requested capture for scalar searches, even for group numbers above
nine. A skipped or nonexistent group produces NULL for regexp_substr and
zero for regexp_instr. A participating empty group has a real position.

The scalar searches accept ASCII case flags i and c, newline modes n, m,
p, w and s, and expanded or tight syntax with x and t. The global flag
produces a parameter error. The chr function converts an int4 Unicode code
point into UTF-8 text and rejects zero, negatives, surrogates and values
above U+10FFFF.

## Scope

Patterns are limited to 4,096 bytes, input to 256 KiB and scan work to
4,194,304 steps. Group alternatives also work in regexp_replace. The
simpler predicate and two-argument substring matchers retain their existing
syntax. Anchors inside groups, variable-width backreferences, lookaround,
repeated groups, locale-specific folding and b, e and q flags remain
unsupported. Equal-length paths favor consumption and then the earlier
alternative. Ambiguous subexpression precedence may differ from PostgreSQL.
See [capture arrays and splitting](REGEXP-MATCHES.md) for related functions.

## Verification

Run from the repository root with the pinned PostgreSQL 18.7 installation.

~~~sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regexp_count.py && python3 tests/regexp_replacements.py && python3 tests/query_regex.py && python3 tests/optional_regex.py && python3 tests/substring_similar.py && python3 tests/search_fields.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
~~~

The scalar comparison matched PostgreSQL on 97 observations, including
all 57 unchanged statements from strings.sql lines 253–321. The additional
cases cover UTF-8 positions, skipped and empty groups, grouped alternatives,
newline flags, invalid code points, table inputs and prepared parameters.
Checks include result rows, column types and names, error fields and inferred
parameter types. Native tests also verify explicit errors for unsupported
group anchors, variable-width references and excessive pattern expansion.

The two replacement suites matched 65 and 18 observations. The optional group,
substring and text field suites matched 513 pairs, 69 observations and 27
observations respectively. These comparisons cover part of strings.sql.

Strict lint passed with Rust 1.86.0 and 1.99.1. The server unit binary
passed 479 tests with six ignored.
