# Text prefix indexes

Slice 011b107 enables ordinary indexes like the one on post custom
fields at line 36062. Quoted and unquoted calls to left accept a text
or varchar column and a signed int4 literal. Generated names use the
function name. The shared [expression key path](EXPRESSION-BTREE-KEYS.md)
evaluates the [UTF-8 left function](TEXT-LEFT.md) after predicate filtering.
Computed lengths and unique prefix indexes remain unsupported.

The live comparison checks six indexes before and after another write on
append WAL and preallocated checkpoints. Its 24 stored order comparisons
cover a tie on the first 200 multibyte characters, negative and zero lengths,
NULL placement, repeated calls, mixed lower and boolean expressions, INCLUDE
payloads, generated names, fragmented COPY and restart.

## Reproduce

Run in the project Nix shell.

```sh
cargo build --bin squeal && python3 tests/left_btree.py
make lint test test-unique-indexes test-brin
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-left-btree-keys/strict --timeout 1800
```

Strict replay created 718 of 904 explicit indexes and stopped on the
pattern operator in the partial unique index at line 37042. The SQLSTATE
was 42601 and psql exited 3 without a timeout. No upstream regression
credit was added.

Lint, 396 Rust tests, 22 Python tests and 202 storage tests passed.
The SQL suite matched 2,074 differential statements. Existing planner
error phase and COALESCE metadata differences remain.
