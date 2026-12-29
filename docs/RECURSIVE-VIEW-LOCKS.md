# Locking views with cycles and invoker permissions

Slice 256 permits a view to depend on another view that leads back to it.
Stored definitions bind against source descriptors. Query execution still
checks the expansion graph and reports 42P17 for a cycle. Catalog validation
checks normal expansion and uses descriptor binding when a recursive rule
prevents expansion. DROP VIEW CASCADE traverses regular view dependencies
and removes affected definitions, ACLs and comments together.

LOCK traverses view dependencies under the owner by default. WITH
(security_invoker) uses the requesting role for the next dependency.
Permissions on an inherited parent cover locking its descendants.

This change covers regular views and explicit locks. General SELECT by other
roles, cascading to materialized views and other kinds of dependencies are
outside the supported scope.

## Reproduction

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/recursive_view_locks.py
RUST_MIN_STACK=8388608 make lint test
```

The paired test checks 49 observations across restart. The unchanged
test_setup and lock probe agrees on all explicit locks and cascading DROP
output. The remaining differences are named schema paths, ALTER ROLE SET
and the atomic operations export.

## Recursive view recovery · slice 403

The original corruption test redirected `ledger.n` to `ledger_view.n`.
Both occupied the first column and had type integer. The resulting
recursive rule recovered successfully, so waiting for startup failure
timed out. Selecting from the recovered view reported infinite recursion.

The revised test selects `ledger.label`, the second column, into a
one-column view. Redirecting the stored dependency to the view's own OID
now leaves the second attribute unbound. The test reads the rewritten
checkpoint and WAL records back, verifies their checksums and the cycle
edge, and requires startup to report `stored view attribute no longer exists`.
The other corruption cases also require a catalog validation error.

The test-only branch used the main checkout's debug executable and pinned
reference installation through a shared `.cache`. With an existing debug
build in the current checkout, run the second command directly.

```sh
cp /home/ducks/dev/squeal/target/debug/squeal target/debug/
TMPDIR=/tmp nix-shell --run 'python3 tests/storage.py StorageTest.test_view_corruption_rejected_with_valid_checksums StorageTest.test_view_definitions_and_reads_survive_recovery && python3 tests/recursive_view_locks.py && make check && git diff --check'
```

Both targeted storage tests passed, including ten corruption subcases.
The separate recursive lock and restart test matched PostgreSQL on 70
observations, including SQLSTATE 42P17 when reading a legal recursive
definition. This check covers catalog recovery and leaves the storage
format and server validation unchanged.
