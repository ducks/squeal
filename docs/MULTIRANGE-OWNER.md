# Range ownership and USAGE

Squeal records ownership and grants against the range OID. A companion
multirange has the same owner and uses the same USAGE permissions. Direct
ownership changes and privilege grants or revocations on the companion
produce PostgreSQL's distinct errors and hints.

The default grants include PUBLIC and the owner. Revoking both leaves
an empty ACL. The owner can still manage grants and drop the range.
ALTER TYPE OWNER TO and REASSIGN OWNED transfer an explicit owner grant.
The pg_type catalog derives the companion owner from the range. Its
typacl is NULL. Explicit range grants appear in the range row.

Table creation checks the active role against the range ACL for direct
columns and for array element types. Role membership and superuser status
apply. Temporary DDL borrows range definitions and permissions from the
current transaction snapshot. Temporary relations and their data stay
session-local. Direct DROP TYPE checks dependent temporary columns in the
same session as well as persistent dependencies.

## Verification

Use the pinned PostgreSQL 18.7 installation.

~~~sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_owner.py && python3 tests/type_ownership.py && python3 tests/custom_multiranges.py && python3 tests/catalog_acl_arrays.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/multirange_owner.py && python3 tests/temp_tables.py && python3 tests/temp_ctas.py && python3 tests/temp_keys.py && python3 tests/user_ranges.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
~~~

The role comparison matched 79 observations, including a Squeal restart,
transaction rollback, reassignment, role inheritance, direct ACL inspection,
owner self-revocation, failed grants and dependency errors. It compares
command tags, row descriptions, values and diagnostic fields.

The earlier suites matched 30 ownership observations, 199 custom multirange
observations per WAL layout, 21 catalog ACL checks, 39 temporary table
observations, 17 temporary CTAS observations, ten temporary key checks
and 41 user range comparisons per layout.

Strict lint passed with Rust 1.86.0 and 1.99.1. The server unit binary
passed 480 tests with six ignored.

## Boundaries

This branch compares scalar companion columns in place of the two
multirange array declarations in multirangetypes.sql lines 715 and 717.
After integrating the separate array type registration work, run
`TMPDIR=/tmp nix-shell --run 'python3 tests/multirange_owner.py --arrays'`
to select those original statements. The test queries pg_type directly.
The full psql type listing and whole-file compatibility require separate
verification.

Only owner-managed grants are supported. Delegated grant options, general
type privileges outside range types and tracking dependencies on temporary
tables in other sessions remain outside this slice.
