# Integer domain constraints

Slice 662 adds NOT NULL and bounds on int4 domain values. The parser
accepts an optional NOT NULL followed by one CHECK with integer comparisons
using <, <=, > or >= joined by AND. The catalog persists the null constraint
and validates the predicate descriptors on recovery. NULL passes ordinary
inequalities and fails a domain NOT NULL with SQLSTATE 23502. A false CHECK
reports 23514. Omitted columns and text array inputs also need validation.

## Verification

Run in nix-shell from the slice worktree with the pinned PostgreSQL 18.7
reference.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo build --bin squeal
python3 tests/int_domain.py
python3 tests/container_domains.py
python3 tests/domain_range_subtype.py
make lint
RUST_MIN_STACK=8388608 make test
```

All 29 new observations and 33 container domain observations matched in
each WAL layout. All 19 range subtype checks matched across restart.
Lint passed along with 512 Rust tests and 26 Python tests. Six Rust
tests were ignored. A first run exposed a restart failure for existing
ranges over unconstrained domains. Their endpoints now decode through
the base type before registry validation. The parser and registry both
reject constrained domain range subtypes.

## Limits

Arbitrary expressions, named domain constraints, multiple CHECK clauses,
ALTER DOMAIN and complete domain constraint catalog metadata remain outside
this slice. The drop_if_exists regression also exercises other object
families and does not yet pass.
