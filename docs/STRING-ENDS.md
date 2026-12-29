# String reversal and trimming

SQL TRIM accepts BOTH, LEADING or TRAILING and lowers to btrim, ltrim
or rtrim. The one-argument text form removes spaces. An explicit trim
set operates on Unicode code points for text and on octets for bytea.
The binary reverse overload reverses bytes directly without encoding
them as text. The functions propagate SQL nulls.

Run in the Nix shell with the pinned PostgreSQL reference.

```sh
cargo build --bin squeal
python3 tests/string_ends.py
for t in fields operators arithmetic aggregates justify; do python3 tests/interval_$t.py || exit 1; done
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal functions
```

All 49 string checks matched the reference, including the original reverse
and TRIM statements. The shared query comparison helper also passed 334
interval checks. All 12 selected function tests and strict lint passed.
SQL regular expression substring syntax remains a separate gap. These
overloads do not establish complete pg_proc catalog coverage.
