# Conditional returns in scalar PL/pgSQL functions

Slice 529 supports one IF statement with optional ELSIF arms and a required
ELSE arm. Each arm contains exactly one scalar RETURN. The parser lowers this
form to a searched CASE. The existing routine compiler binds each condition
and result with typed arguments, then the evaluator runs only the chosen
result. This keeps strictness, function identity and nested calls in the
normal routine registry.

The live test reads the integer-backed type definitions, casts and four
comparison function declarations from PostgreSQL 18.7 expressions.sql.
It checks all nine ordered pairs of NULL, 0 and 1 through the equality
function, its PL/pgSQL negation and an additional SQL wrapper. It repeats
the calls after replacement, rollback, replacement with COALESCE and a
Squeal restart. A named-argument division function exercises a NULL
condition, ELSIF and lazy evaluation at zero.

The supported branch types must resolve to a common CASE type compatible
with the declared result. General PL/pgSQL assignment conversions, nested
statement lists and fallthrough are outside this slice. These comparisons
exercise direct routine calls. They do not cover operator classes, hash
execution or a complete expressions.sql run.

## Verification

All 64 comparison statements matched the PostgreSQL 18.7 reference,
including the restart checks. The dynamic cursor compiler now checks
for an EXECUTE token before parsing a leading IF, leaving integer-returning
conditionals to the scalar parser. All 31 portal startup observations and
46 cast observations per WAL layout still matched. Lint passed with Rust
1.99.1 and 1.86.0.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/base_comparisons.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/portal_startup.py && python3 tests/create_cast.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```
