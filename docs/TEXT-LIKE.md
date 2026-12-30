# Text pattern predicates

The topic custom fields index at dump line 37042 restricts uniqueness to
rows matching `'slack_thread_id_%'`. Each underscore matches any one
character. This includes names such as `slackÄthread雪id!` and excludes
`slack_thread_id`, which lacks a character after the final `id`.

Squeal supports case-sensitive `~~`, `LIKE` and `NOT LIKE` on text and
varchar. A percent sign matches zero or more UTF-8 characters. Backslash
quotes the next character. NULL in either operand propagates. LIKE has the
same precedence as IN, below generic operators such as `~~` and `->>`.

The Discourse search filter combines a case-sensitive check on field names
with a case-insensitive search for text such as `value ILIKE '%garden%'`.
`ILIKE` and `NOT ILIKE` have the same precedence, wildcard behavior and
NULL handling as LIKE. The reference C locale folds ASCII letters only,
so garden matches GARDEN and É stays distinct from é. The operator
spellings `~~*` and `!~~*` and ILIKE index predicates remain unsupported.

The matcher retains two cursors at the most recent percent sign and
retries the suffix one character later on mismatch. It does not recurse
or allocate a pattern-sized buffer. Repeated matching can still take
quadratic time. Each evaluation permits 4,194,304 matching steps plus
linear scanning of wildcard runs, then returns SQLSTATE 54000.
[Custom ESCAPE clauses and binary LIKE](LIKE-ESCAPE.md) are covered by
slice 496. Non-default collations and quantified patterns remain unsupported.

## Reproduction

Run against the pinned PostgreSQL 18.7 build in the project Nix shell.

```sh
make lint test
cargo build --bin squeal && python3 tests/text_like.py
```

The live probe exercises 221 subject and pattern pairs including escaped
wildcards, newlines, combining characters and non-BMP input. It compares
text and binary parameter handling, then creates a filtered unique index,
checks failed builds and multirow writes, and sends COPY in one-byte
chunks. It checks duplicate enforcement after restart using append WAL
and a preallocated WAL with checkpoint interval 1.

All 46 comparisons per layout passed, including the captured user field
join with an empty ID filter and a variant containing searchable, private,
matching, unrelated and NULL values. The six wire conversations include
LIKE, ILIKE and NOT ILIKE. The separate searchable field suite
(`python3 tests/search_fields.py`) matched 27 observations.
The full restore, storage and SQL differential suites and upstream
regression schedule were outside this focused run.
