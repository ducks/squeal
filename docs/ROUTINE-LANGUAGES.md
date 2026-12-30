# Routine language and variadic type OIDs

Slice 533 adds prolang and provariadic to pg_proc, including the attribute
numbers used by column privilege checks. Existing indexes keep their column
positions. The two-argument lpad and rpad wrappers use SQL. Other registered
pg_catalog procedures use internal. User functions derive their language
from the stored signature or trigger definition, and extension input
functions use C.

PostgreSQL 18.7 pg_language.dat defines OIDs 12, 13 and 14 for internal, C
and SQL. A fresh pinned cluster reports 12777 for the default PL/pgSQL
extension via `SELECT oid, lanname FROM pg_language`. That last OID is
specific to the pinned initialization. This slice does not implement
pg_language, language DDL or extension reinstallation.

All current registered signatures are nonvariadic, so provariadic is
zero. Future variadic signatures will need an element type OID and call
binding support. The test compares names and both fields by OID across
the registered builtin inventory. It also creates SQL, scalar PL/pgSQL,
trigger and internal functions and checks them again after restart.
C module loading and extension inputs are outside the live comparison.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/routine_languages.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```

All 407 builtin rows and four user routines matched PostgreSQL 18.7,
including after restart. Lint passed on Rust 1.99.1 and 1.86.0.
