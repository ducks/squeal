# Integer absolute keys

PostgreSQL 18.7 matched all 16 observations per WAL layout. These
cover duplicates during index creation and writes, independent NULL
keys, overflow at the minimum int4, concurrent rebuilds and restart.
The first comparison found missing conflict detail. The corrected
version prints the expression and its value. Arbitrary numeric
expressions and wider integer inputs remain unsupported.

Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/absolute_integer_index.py && make lint
```
