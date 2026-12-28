# Integer operations and display

`CAST(expression AS type)` uses the parser and typed conversions shared
with postfix casts. A numeric `float8(value)` call returns double
precision and keeps the function label. Integer complement preserves
the signed input width. Integer AND, OR and XOR use the wider operand
type, including mixed int2, int4 and int8 expressions. NULL propagates.

Integer `to_char` accepts grouping, decimal digits, zero padding,
signs, ordinal suffixes, angle brackets, quoted text, fill mode, scaling,
Roman numerals and scientific notation. Decimal scaling checks both
the factor and its product at the resolved int4 or int8 width.

Scope is the C locale and integer inputs. Scientific masks take one
leading 9 and up to 64 fractional nines. Roman masks accept an optional
fill prefix. The mask must be shorter than one MiB. This slice does not
provide numeric or floating-point formatting, full diagnostics for
conflicting masks or a general type-name function resolver.

## Verification

Run from the pinned shell.

```sh
make lint test
cargo build --bin squeal
python3 tests/int8_regression.py
python3 tests/integer_format.py
```

The upstream schedule creates and populates INT8_TBL in test_setup
before int8 runs. No other test in the int8 group supplies its data.
Use a fresh Squeal database named regression with the PostgreSQL 18.7
test module and the pinned data directory enabled. Set REF to the
absolute reference build root and PORT to that server's port.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup int8
```

The pinned run passed both unchanged files. The differential matched
140 comparisons covering result widths, signed limits, mixed types,
NULLs, casts, labels and C-locale masks. The existing integer format
suite also matched on all 80 observations.
