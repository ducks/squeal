# Dynamic temporary table creation

Anonymous blocks can use EXECUTE format(...) with one generated
temporary CREATE TABLE statement. The session evaluates format through
a scalar projection, including scalar subqueries, then parses the text
and executes it inside the same transaction. The command is bounded by
the existing anonymous block byte limit. Additional statements and
arbitrary procedural control flow are outside this path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/dynamic_temp.py
python3 tests/ctas_functions.py
make lint
bash scripts/index-prerequisites.sh target/debug/squeal test_setup temp
```

Both WAL layouts matched 32 observations against PostgreSQL 18.7.
The extra Squeal-only check rejected a second command before creating
the first table. All 17 CTAS routine comparisons and lint passed.
The unchanged replay passed test_setup and matched the generated CHECK
section of temp. Other differences included temporary schema lookup
and partitioned tables.
