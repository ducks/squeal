# Index maintenance messages

PostgreSQL 18.7 matched all ten message checks per WAL mode and 15
storage checks. Ordinary tables without indexes or TOAST report the
absence of rebuild candidates. Verbose table rebuilds identify the
indexes that were rebuilt. The test checks the severity, code and
primary text. It omits machine-specific timing details.
Verbose concurrent mode remains unsupported.

Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_messages.py && python3 tests/reindex_storage.py && make lint
```
