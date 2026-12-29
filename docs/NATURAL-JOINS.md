# Natural joins

The binder finds common names in left-side visible column order, including
when the input already has merged columns from an earlier join. JOIN USING
then supplies null-sensitive equality, qualified access and the merged
projection. With no common names the condition is true. The existing key
limit and matching-type requirement apply. Right and full natural joins and
stored view definitions with this syntax remain unsupported.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/join_using.py && make lint'
```

All 29 join comparisons matched PostgreSQL 18.7. The three natural joins in
the unchanged range script matched, with unrelated range differences remaining.

The previous unsupported-syntax unit case now compares all 101 natural
self-join rows with JOIN USING and checks the single merged column. NATURAL
FULL JOIN still has a negative test. `RUST_MIN_STACK=8388608 make test` passed.
