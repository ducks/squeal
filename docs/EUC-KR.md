# EUC_KR conversion in a UTF8 database

Squeal uses UTF8 for database storage and reports that name through
getdatabaseencoding(). The PostgreSQL 18.7 euc_kr file checks this
setting before issuing one multibyte substring query. Both statements
are standalone. They use no earlier setup, fixture rows or extensions.

convert_from(bytea, name) accepts EUC_KR and UTF8, including the Unicode
alias. Invalid UTF8, embedded NUL and malformed EUC_KR sequences raise
22021. A well-formed pair with no Unicode mapping raises 22P05.
Other source encodings return 0A000. Precise text for error messages
and PostgreSQL's complete encoding name registry remain open.

For EUC_KR, each pair must use 0xA1 through 0xFE in both positions.
This excludes UHC extensions recognized by encoding_rs 0.8.35. The
PostgreSQL mapping also assigns 0xA2E8 to U+327E, the Korean postal
symbol, so the decoder handles it at character boundaries.

POSITION(needle IN haystack) returns a one-based character offset or
zero for no match in text. See [binary POSITION](BYTEA-POSITION.md)
for byte offsets and overload resolution.

## Verification

```sh
make lint test
cargo build --bin squeal
python3 tests/euc_kr.py
```

The comparison matched 39 observations and all 8,836 two-byte pairs
against PostgreSQL 18.7. The reference mapped 8,227 pairs and rejected
609 unmapped pairs. The test also compares parameter types, UTF8 input,
malformed sequences, NULLs, views and character positions.

The pinned pg_regress command below ran against a fresh Squeal process
started with --database regression. Set REF to the absolute path of a
verified reference build and PORT to the loopback port. The unmodified
primary output includes position 5, confirming the test ran past its
encoding guard.

```sh
REGRESS="$REF/postgresql-18.7/src/test/regress"
OUT=$(mktemp -d)
cd "$OUT"
"$REF/build/src/test/regress/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$REGRESS" --outputdir="$OUT" --expecteddir="$REGRESS" \
  --dlpath="$REF/build/src/test/regress" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing euc_kr
cmp "$REGRESS/expected/euc_kr.out" "$OUT/results/euc_kr.out"
```

Input SHA256 was 85008ad9da9fbfc232e854af648f16f4d96ba3bb985915957b360e3e09a1dce9.
Expected and actual output SHA256 was 59adf237bf0bfe94df73545bc3673a14c68a4c3f5b49d43a4bee17e042aa43f6.
This verifies the UTF8 path only. An EUC_KR database and its native
substring implementation remain out of scope.
