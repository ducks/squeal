# Concurrent single-index BRIN rebuild

Slice 712 handles REINDEX INDEX CONCURRENTLY on an ordinary persistent
BRIN index. It rebuilds that index from the current heap with its
existing keys, classes, options and page grouping. It allocates a new
identity, transfers descriptions and drops stale estimates. Unrelated
indexes and their pending ranges are left alone.

The command uses the existing maintenance path. It takes a snapshot,
builds off-lock, then checks the generation again before publication.
If necessary, it retries once under the publication lock and checks
that the requested index identity has survived. The operation is
rejected inside an explicit transaction.

## Verification

Inside nix-shell with the pinned PostgreSQL installation and
[focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_reindex.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin/' /tmp/brin655.sh >/tmp/brin712.sh
bash /tmp/brin712.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The differential test matched 26 observations on each WAL layout.
It also checked that only the requested index changed OID and verified
range state and results after restart.

In unchanged pair-xLLD8S, test_setup passed and the concurrent rebuild
following a redundant update matched in brin. The file still fails on
missing operator classes and other independent differences.

Lint passed. The server suite passed 506 tests, including description
transfer, with six ignored and the known snapshot budget failure
tracked in slice 715.

## Limits

Other index families and temporary indexes are outside this change.
The existing generation-based concurrency protocol differs from
PostgreSQL's multi-phase locking and invalid-index handling. These
comparisons exercise the command and its persisted result. They do
not establish concurrent workload or isolation parity.
