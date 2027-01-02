# Resolve session and transactional heap method defaults

A validated alias participates in SET, SHOW, RESET, SET LOCAL and savepoint rollback. CREATE uses explicit or inherited storage before session defaults. Partition roots without explicit or inherited storage keep relam zero. ALTER SET ACCESS METHOD DEFAULT resolves the current default on stored relations. Both WAL layouts matched 26 observations after restart. Dynamic SQL setting changes remain limited to builtin heap. Focused pinned replay in evidence/runs/pair-slHHrJ passed test_setup and create_index, with remaining create_am differences including GiST aliases.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/default_method.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
