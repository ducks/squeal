# Integer radix conversion

Run `cargo build --bin squeal && python3 tests/integer_radix.py && python3 tests/builtin_signatures.py && make lint`.

All 31 radix observations matched PostgreSQL 18.7, including 12 unchanged
strings.sql queries plus signed limits, zero, typed NULLs and ambiguity
diagnostics. The five adjacent catalog signature checks also passed.
The selected int4 or int8 overload determines the two's-complement width.
Both smallint and unknown inputs need an explicit cast to disambiguate.
This checks individual expressions. The rest of strings.sql still needs
pattern matching, text operations, binary functions and storage support.

## Inventory check (501)

The first merged unit run used the inventory's default NULL expectation
for three calls with -1. The corrected test asserts the 32-bit representation
in every base. No engine or upstream fixture changes were necessary.
`make lint && RUST_MIN_STACK=8388608 make test` passed 490 Rust tests
with six ignored. One Python check needed the local reference build, so
`python3 -m unittest discover -s tests -p 'test_*.py'` ran again in the
primary worktree with all 26 passing.
