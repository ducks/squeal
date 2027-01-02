# Merge matching local and inherited CHECK definitions

Merging the same named and enforced CHECK emits the inherited
constraint notice and retains local status together with the number
of contributing parents. Conflicting definitions still fail, and
expression equality requires matching stored text.

Both WAL layouts matched 12 PostgreSQL observations including notices,
enforcement and metadata after restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/merge_inherited_checks.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
