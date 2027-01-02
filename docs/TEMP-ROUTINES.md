# Temporary SQL routines

An SQL function created explicitly in pg_temp belongs to the session
catalog. Its namespace is the local namespace OID. Simple direct calls
with an explicit qualifier use that registry. Unqualified calls keep
the public routine even when pg_temp is first on the search path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_routines.py
python3 tests/temp_path_order.py
make lint
bash scripts/index-prerequisites.sh target/debug/squeal test_setup temp
```

PostgreSQL 18.7 matched 28 routine and 52 search path observations per
WAL layout. Separate session checks confirmed isolation. Lint passed.
The replay passed test_setup. The first remaining difference in temp
was a checked domain. Calls mixing registries, temporary procedures
and temporary PL/pgSQL routines remain outside this slice.
