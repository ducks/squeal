# SQL pattern substring and SIMILAR TO

`substring(input SIMILAR pattern ESCAPE escape)` matches the whole input.
The three-text-argument call and the older FROM / FOR spelling use the same
operation. The escape character followed by a double quote separates sections.
Without separators the result is the entire match. With one separator the
result follows the prefix. With two, it lies between the prefix and suffix.
Each section has its own alternation scope. The matcher checks UTF-8 boundaries
in order of shortest prefix and then longest middle, including empty captures.
No match gives SQL NULL.

`SIMILAR TO` and `NOT SIMILAR TO` share the translator. The default escape
is backslash. An empty escape disables escaping. The translator tracks
bracket expressions when expanding SQL wildcards and grouping parentheses.
EXPLAIN renders the translated constant pattern on a planned table filter.
The two-argument POSIX substring operator retains its own matching rules and
can now distinguish an unmatched optional group from a captured empty string.
Integer slicing also accepts FOR alone or before FROM.

## Checks on PostgreSQL 18.7

Run from the repository root with the pinned reference installed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/substring_similar.py && python3 tests/optional_regex.py && python3 tests/query_regex.py && python3 tests/search_fields.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```

The new comparison matched 69 observations, including all 39 SELECT and
EXPLAIN statements on lines 139–221 of the unchanged `strings.sql`. A fresh
one-column text table supplies the plan prerequisite. Nine plan comparisons
run before inserting rows for independent predicate, ordering and capture
checks. The comparison covers returned columns, type OIDs, values, error
diagnostics and inferred parameter types. This is partial script evidence.

The existing suites matched 513 optional regex pairs, 18 regexp_replace
observations and 27 text and field observations. Strict lint passed on
Rust 1.99.1 and 1.86.0.

## Limits

Patterns are limited to 4,096 bytes. The compiled regex and DFA cache each
have a 1 MiB limit. Matching charges input and expression lengths against a
shared work budget per call. Ambiguous separators on long strings can hit the
budget. Two native checks require 54000 on excessive pattern length and work.

Execution uses the Rust regex engine for translated sections. Advanced
PostgreSQL regex extensions, locale-dependent classes, backreferences,
lookaround and complex POSIX captures remain outside the supported subset.
The table plan renderer covers constant patterns and escapes. No whole-file
pass, durability or performance claim is made.
