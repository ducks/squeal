# Qualified identifiers

`parse_ident(text [, strict => boolean])` splits a qualified name into
a text array. Unquoted ASCII letters fold to lowercase. Double quotes
preserve case, spaces and dots, and doubled quotes yield one quote.
Strict parsing rejects trailing input. A cast to `name[]` applies the
63-byte limit separately to each component. The scalar function also
works as a single-row FROM source without lateral references.

Text concatenation, repeat, one-dimensional subscripts and format
(`%I`, `%s` and `%%`) support rebuilding names. Width and positional
modifiers are unsupported. Escape strings handle octal input and
common character escapes. Hex and Unicode escapes are unsupported.

Simple-query DO accepts an anonymous block with local text and text[]
variables, assignments and RAISE NOTICE. Expressions use the SQL binder
and evaluator. Blocks allow up to 64 KiB of source, 64 variables, 256
statements and 8 MiB of cumulative assignments and notices. This subset
excludes procedural control flow and embedded table queries.

## Verification

`cargo build --bin squeal && python3 tests/parse_ident.py` matched 41
PostgreSQL 18.7 observations. The comparison covers prepared arguments,
array casts, quoting, errors, notices and message filtering.
`make lint test` passed.

The unchanged `name.sql` creates its own table. For the standalone check,
start Squeal with a fresh store and `--database regression`. Set `PORT`
to its loopback listener port and `REF` to the absolute reference root.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing name
cmp "$OUT/results/name.out" "$TESTS/expected/name.out"
```

The standalone test passed with byte-identical output after integrating
name regex comparisons. Both outputs had SHA-256
`9d043bb10d2e0625b5dfcd7bf455c6bf4a15c6e6f076b414a69b5fb5d4c11967`.
This check covers only the standalone file.
