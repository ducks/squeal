# Concurrent build notices

The worker keeps notices with its candidate catalog. The session
reports those notices after successful publication. A stale candidate
is discarded along with its notices and the retry produces its own.
The client message level applies before delivery.

Both WAL layouts matched 42 observations against PostgreSQL 18.7,
including conditional ordinary and unique indexes, warning-only
clients and recovery. Lint and 516 binary unit tests passed with six
ignored. The live checks do not force a generation conflict.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_if_absent.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
