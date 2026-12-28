# Money operators

The money scalar retains its canonical C-locale storage text. Arithmetic
uses checked signed 64-bit cents. Integer division truncates toward zero,
floating-point scaling rounds ties to even, and money divided by money
returns double precision. Numeric casts use decimal arithmetic at the
cent boundary. Ordering compares sign and magnitude. The supported
cash functions are cashlarger, cashsmaller and cash_words.

This slice covers the C monetary locale with two fractional digits.
Money indexes, money aggregates and binary wire formats are outside
its scope. Constant arithmetic errors may follow a row description in
Squeal because the executor evaluates them at runtime.

## Verification

Run in the pinned shell.

```sh
make lint test
cargo build --bin squeal
python3 tests/money_operators.py
python3 tests/discovery_address_money.py
```

The first differential matched PostgreSQL 18.7 across 37 statements,
including assignment, signed bounds, numeric rounding, division by zero,
negative ordering, English amounts, result metadata, SQLSTATE and primary
messages. Recovered values also matched after a native restart. The
existing address and money test matched on 59 cases.

The unchanged money regression passed on an isolated Squeal database.
Set REF to the pinned PostgreSQL reference and PORT to the server
port for a fresh database named regression.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing money
```
