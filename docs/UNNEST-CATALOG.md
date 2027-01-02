# Array unnest procedure identity

The pg_proc row for the anyarray overload uses the pinned procedure OID,
internal symbol, strictness, volatility and set-returning signature.
pg_description includes the corresponding built-in description.
The executor already expands arrays in target lists, table functions
and unary operators. Other overloads and planner support hooks remain
outside this change.

Run in a Nix shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0

```sh
cargo build --bin squeal
python3 tests/unnest_catalog.py
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/oid1073.sh
echo 'regress test_setup type_sanity opr_sanity tsrf oidjoins' >> /tmp/oid1073.sh
bash /tmp/oid1073.sh target/debug/squeal
make lint
```

Each WAL layout matched PostgreSQL on 17 observations including restart.
All five unmodified PostgreSQL 18.7 files passed together. Running
oidjoins after tsrf checks the operator's procedure reference. The first
attempt without the built-in description failed opr_sanity.
