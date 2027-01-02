# Named ALTER INDEX column options

A named ALTER COLUMN SET option list is parsed before lookup. Missing
relations and non-index relations report the corresponding lookup errors.
A valid index reports SQLSTATE 42809 with a detail distinguishing ordinary
and partitioned indexes. The relation kind comes from the owning table.
The named form leaves columns and statistics untouched. Positional ALTER
COLUMN SET STATISTICS continues through the existing statistics path.
The partitioned index definition now includes ON ONLY.

## Verification

Inside nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_column_options.py
python3 tests/index_statistics.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

All 24 observations per WAL layout matched PostgreSQL 18.7. The existing
14 index statistics comparisons passed as well. In pair-dIDMkm test_setup
passed and both named ALTER INDEX diagnostics matched. The btree_index
file still differs on plans, index options, casts, expressions and large
series and loop workloads. Named ALTER COLUMN SET STATISTICS is outside
the supported grammar.
Lint and 512 binary tests passed with 6 tests ignored.
