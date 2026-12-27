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
