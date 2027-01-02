# Upstream tsdicts prerequisite audit

The pinned PostgreSQL 18.7 script uses built-in text search templates, the
installed sample dictionaries and English stop words. It creates its own
dictionaries and configurations. Its catalog reads inspect those objects,
with no dependence on tsearch or other earlier test tables.

## Verification

Run inside TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell.
The audit used the server built in /tmp/sq734 through 1055 with SHA-256
c22a59987f765903f3008aa8dfc08f548b85e97209b2d57eaf49a0c47aa99748.
Use target/debug/squeal in place of that absolute path for a local rebuild.

```sh
cargo build --bin squeal
set -e; for f in search_fields search_vector search_addresses query_match query_rank tsvector_storage; do python3 tests/$f.py; done
set -e
cargo fmt
cargo test --bin squeal-regress
cargo build --bin squeal-regress
target/debug/squeal-regress run --engine reference --reference-build .cache/core-reference --profile tsdicts
target/debug/squeal-regress run --engine squeal --server /tmp/sq734/target/debug/squeal --reference-build .cache/core-reference --in-memory --profile tsdicts
make lint
```

All six related checks, 15 runner tests and lint passed. The independently
initialized reference run 1798860936764795899-4132934-reference and Squeal
run 1798860950584257825-4134043-squeal produced identical tsdicts outputs
with SHA-256 965d3370082fe2135f02a7c53b307147aaaa68f96e689c00a940bf222ed51ccb.

## Limits

These isolated runs do not change the full schedule count. Only Squeal's
own successful result is eligible for credit. This audit covers neither
durability nor transaction isolation.
