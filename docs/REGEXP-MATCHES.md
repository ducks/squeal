# Regex capture arrays and splitting

Squeal implements the two- and three-argument text overloads for four
PostgreSQL 18.7 functions.

| Function | Result | No match |
| --- | --- | --- |
| regexp_match | First capture array | NULL |
| regexp_matches | One capture array per selected match | No rows |
| regexp_split_to_array | Array of text fields | Array containing the input |
| regexp_split_to_table | One row per field | One row containing the input |

Array elements follow capture order. A missing optional group returns a
NULL element. A participating empty group returns an empty string. With no
capture groups, the array contains the entire match. Noncapturing groups
`(?:...)` leave capture numbering unchanged. Only regexp_matches accepts
the global flag. Without that flag it returns at most one row.

The split functions ignore capture groups. They skip zero-width separators
at the beginning, end or immediately after a separator. Consuming separators
at either edge or next to one another can produce empty fields. NULL inputs
give scalar NULL or an empty row set.

## Execution and bounds

The two set-returning functions use function scans in FROM, including
references to preceding sources. They also work as a sole target without
FROM or WHERE. Mixed target lists, nested set-returning calls and projection
of a set-returning function over another source remain outside this slice.

The shared [regex search](REGEXP-COUNT.md) limits on pattern size, input
size, flags and work apply. Capture arrays support up to twelve groups.
The scanner retains pairs of byte offsets per group and extracts original
UTF-8 text from the chosen path. Split calls omit capture storage. Each
call supports up to 10,000 rows or split fields. Array validation and
query-wide limits still apply.

Atom repetition accepts equal bounds, including the two-number form.
Descending bounds and counts above 255 produce a regex error. Repeated
groups and variable repetition bounds in braces remain unsupported.

## Verification

Run with the pinned PostgreSQL 18.7 installation.

~~~sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regexp_matches.py && python3 tests/regexp_count.py && python3 tests/regexp_replacements.py && python3 tests/query_regex.py && python3 tests/optional_regex.py && python3 tests/substring_similar.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
~~~

The comparison matched PostgreSQL on 74 observations, including the 35
unchanged statements from strings.sql lines 327–383. It compares rows,
column names and types, diagnostics, inferred parameters and prepared
execution. A generated table covers 130 input and pattern pairs. Native
checks exercise the capture count and result limits.

The previous suites matched 97 scalar search observations, 65 and 18
replacement observations, 513 optional group pairs and 69 substring
observations. The server unit binary passed 480 tests with six ignored.
These comparisons cover part of strings.sql.
Strict lint passed with Rust 1.86.0 and 1.99.1.
