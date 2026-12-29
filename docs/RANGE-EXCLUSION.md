# Immediate range exclusions

CREATE TABLE supports a GiST exclusion on an int4range with &&, or a pair
of columns with int4range equality followed by range overlap. A table can
carry several such constraints. Each owns a GiST index. The packed tree
searches the first key and Squeal rechecks the operators against heap values.
The second key participates in index and constraint metadata. It does not
provide independent tree pruning.

INSERT checks each staged row against earlier rows. UPDATE checks later
original tuples before they can move, then validates the rebuilt tree against
the final rows. Recovery rebuilds the tree and validates the constraints.
Multiple violations may yield a different first diagnostic than PostgreSQL.
Other operator orders, deferred checks, expression keys and INCLUDE on
compound exclusions remain unsupported. No new isolation, operational
readiness or full upstream regression pass is claimed.

## Validation

From the branch root with the pinned PostgreSQL 18.7 reference available
under .cache/reference, run the following commands.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_exclusion.py && python3 tests/gist_exclusion.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

The paired runs matched 44 range observations and 17 existing box
observations. Cases cover both room and speaker conflicts from rangetypes,
including SQLSTATE 23P01, the message and the key detail in Postgres MDY
format. They also cover adjacent, unbounded, empty and NULL ranges,
multiple tree leaves, named constraints, atomic DDL failure, batch INSERT,
COPY, swaps under UPDATE, DELETE, rollback, catalog definitions and restart.
Separate Squeal startup checks rejected conflicting rows in both a rewritten
checkpoint and a rewritten WAL snapshot.

Rust passed 478 tests with six ignored. Python passed 26 tests. Lint passed
on the earlier Nix toolchain. The current compiler still warns about the
existing fetch_update call in uuid.rs.

After integration, the single-key path returns early to keep the compound
validation compatible with both Clippy versions. The focused comparisons,
unit suite and earlier-toolchain lint above passed again. Running
`TMPDIR=/tmp nix-shell --run 'make lint'` on the current toolchain still
fails with the same diagnostic counts as before the batch, 200 for the
server and 202 for the server test build.
