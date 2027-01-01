# Independent conditional DROP checks

The pinned drop_if_exists file creates its own table, roles, overloaded
routines, conversion and text search objects. Its catalog references
use built-in functions, access methods, and installed text search data.
Its missing-schema checks require no prior user DDL. The standalone profile
now includes it. Full runs still execute it at the original position and
must match in that database.

## Verification

The following commands ran under nix-shell. In the audit worktree run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo test --bin squeal-regress
cargo build --locked --bin squeal-regress
target/debug/squeal-regress run --engine reference --reference-build .cache/core-reference --profile drop_if_exists --timeout-secs 900
make lint
```

In the main checkout the debug server was built from df6334dd.
The report recorded the checkout after the subsequent 673 and 698 merges.
The exact binary SHA256 was
8840a31971366eac9340702e118ef875677ac95cb4362ee8c6422770ebf37ddb.

```sh
cargo build --bin squeal
make lint
/tmp/sq696/target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile drop_if_exists --timeout-secs 900
```

Both fresh databases matched the unchanged file, output SHA256
5ee14e6fcf0c6764e10ec9fdb792450c3ae007ffa6ad0cb8627ca4dc74dc66f1.
All ten runner tests and lint passed. These probes do not change
the full schedule count.
