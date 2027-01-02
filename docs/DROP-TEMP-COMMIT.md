# Temporary table commit actions

The temporary catalog stores commit actions by relation identity.
On commit, DELETE ROWS clears the table and rebuilds indexes while
DROP removes the relation and its indexes. Rolling back the transaction
or a savepoint restores the corresponding temporary catalog. A newly
created table that reuses a dropped name has its own identity.

The drop uses the existing table dependency checks. Automatic cascading
through surviving dependent views and foreign keys is outside this
slice. Temporary contents remain local to the session.

PostgreSQL 18.7 matched 50 temporary commit observations per WAL layout
and 37 temporary COPY checks. Lint and 516 unit tests passed with six
ignored.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/drop_temp_commit.py
python3 tests/copy_temp.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
