# Integer radix conversion

Run `cargo build --bin squeal && python3 tests/integer_radix.py && python3 tests/builtin_signatures.py && make lint`.

All 31 radix observations matched PostgreSQL 18.7, including 12 unchanged
strings.sql queries plus signed limits, zero, typed NULLs and ambiguity
diagnostics. The five adjacent catalog signature checks also passed.
The selected int4 or int8 overload determines the two's-complement width.
Both smallint and unknown inputs need an explicit cast to disambiguate.
This checks individual expressions. The rest of strings.sql still needs
pattern matching, text operations, binary functions and storage support.
