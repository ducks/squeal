# Floating-point btree keys

The reviewables index on line 32975 sorts double precision scores and
timestamps in descending order. Ordinary btrees now accept real and
double precision columns using the existing typed comparison. Both
signed zeros compare equal. NaNs compare equal to one another and above
positive infinity. NULL ordering stays independent of NaN handling.
The index representation and predicate restrictions are unchanged.

The date and float tests share a harness that reads stored positions
from a checkpoint after restart and another insert. The reference uses
PostgreSQL ORDER BY with the insertion position as a final tie breaker.
Inputs exercise existing rows, inserts and byte-fragmented COPY. Each
test checks four indexes on append and preallocated WAL at checkpoint
intervals 1 and 1000.

## Reproduce

Run in the project Nix shell.

```sh
cargo build --bin squeal && python3 tests/date_btree.py
make lint test test-unique-indexes
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-float-btree-keys/strict --timeout 1800
```
