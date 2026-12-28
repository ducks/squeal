# Text regression

The text functions include concat, concat_ws, reverse, right and
quote_literal. The format function supports percent escapes, strings,
identifiers, literals, positional arguments, left alignment and dynamic
or fixed widths. Width and slicing count Unicode characters. Only concat,
concat_ws and format accept the final VARIADIC array syntax in this slice.
The formatter can consume aggregate outputs, including array_agg.

The format and concatenation output limit is one MiB. The direct argument
limit is 100. A variadic call accepts a single array after any fixed
parameters. The to_date parser here handles the YYYYMMDD template with
eight decimal digits. More general templates and PostgreSQL's permissive
date parsing are outside this slice.

## Evidence

The text regression reads TEXT_TBL from test_setup. The two unchanged
files passed in the same database. Additional differential checks matched
51 observations for the text functions, plus 42 identifier observations.
The tests include the one MiB width bound as a native guard.

```sh
make lint test
cargo build --bin squeal
python3 tests/text_regression.py
python3 tests/parse_ident.py
```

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
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup text
```
