# NULL-safe comparisons

IS DISTINCT FROM treats two NULLs as equal and a single NULL as different.
IS NOT DISTINCT FROM reverses the result. Bare NULL operands use a null
test. Typed expressions follow the existing scalar comparison rules.
Row constructors remain outside this slice.

Run in the Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
cargo build --bin squeal && python3 tests/distinct_from.py
make lint test
```

All 36 observations matched, including the outer join used by suggested
topics and a NULL parameter. The [restored forum](TAG-VISIBILITY.md)
passed that filter and failed at MIN(ftl.user_id) in the topic links query.

The following slice added [integer MIN](TOPIC-LINKS.md) for this query.
