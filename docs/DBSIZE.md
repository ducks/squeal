# Size conversion

Spec 093 implements both bigint and numeric overloads of `pg_size_pretty`.
Below 10240 bytes in magnitude, the byte count keeps its decimal scale.
Larger values round to whole binary units with ties away from zero.
Each unit is calculated directly from the original byte count, advancing
at a rounded magnitude of 10240 until PB.

`pg_size_bytes(text)` accepts signed decimal and exponent notation,
optional whitespace and a case-insensitive bytes, B, kB, MB, GB, TB or
PB suffix. Bare numbers mean bytes. It multiplies before rounding and
range checking the bigint result. Both functions inherit Squeal's finite
numeric limits, including 4096 characters for expanded decimal values.
Unquoted integer literals outside the signed bigint range enter the same
numeric path. Bare -9223372036854775808 retains its bigint type.

Run `cargo build --bin squeal && python3 tests/dbsize.py` after preparing the
pinned PostgreSQL 18.7 reference. The comparison covers every statement in
`dbsize.sql` plus additional rounding edges, strict NULL handling, overload
resolution and function identities. It compares result types and rows or
SQLSTATE, primary message, detail and hint.

For the standalone regression, set REF to the absolute reference build root
and PORT to a fresh Squeal server's loopback port with database regression.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing dbsize
cmp "$OUT/results/dbsize.out" "$TESTS/expected/dbsize.out"
```

The 69 comparison queries matched PostgreSQL. The standalone output matched
byte for byte with SHA-256
`7330786a930d99762fafa1e37b816457bb3ab19c74843a7ad84124f95110b042`.
