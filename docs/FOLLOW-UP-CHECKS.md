# Combined checks after the index method run

The checks below cover abd94f2e on integration/after-1075. They use
PostgreSQL 18.7. Focused replays do not change the full schedule score.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check && cargo build --bin squeal
RUST_MIN_STACK=8388608 make test && make lint
for f in $(git diff --name-only d67f13c5 HEAD -- tests); do
    echo "$f"
    python3 "$f" || exit 1
done
PYTHONUNBUFFERED=1 python3 tests/sql_differential.py
bash scripts/index-prerequisites.sh target/debug/squeal test_setup largeobject
bash scripts/index-prerequisites.sh target/debug/squeal test_setup create_type
```

Both files in the large object replay passed. In the second replay,
test_setup passed and create_type failed. The first difference was
a domain over a user-defined varchar type. ALTER TYPE also failed to
set the binary handlers, leaving differences in pg_type. Storage
metadata alone does not establish physical TOAST support.

Formatting and lint passed. All 35 changed Python suites passed.
The server passed 519 tests with six ignored. The runner passed 19
tests and the Python unit suite passed 26. All 2,108 differential
statements matched. The protocol checks still report known gaps,
including errors raised at different phases of execution.
