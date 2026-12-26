# Text pattern predicates

The topic custom fields index at dump line 37042 restricts uniqueness to
rows matching `'slack_thread_id_%'`. Each underscore matches any one
character. This includes names such as `slackÄthread雪id!` and excludes
`slack_thread_id`, which lacks a character after the final `id`.

Squeal supports case-sensitive `~~`, `LIKE` and `NOT LIKE` on text and
varchar. A percent sign matches zero or more UTF-8 characters. Backslash
quotes the next character. NULL in either operand propagates. LIKE has the
same precedence as IN, below generic operators such as `~~` and `->>`.

The matcher retains two cursors at the most recent percent sign and
retries the suffix one character later on mismatch. It does not recurse
or allocate a pattern-sized buffer. Repeated matching can still take
quadratic time. Each evaluation permits 4,194,304 matching steps plus
linear scanning of wildcard runs, then returns SQLSTATE 54000. Custom
ESCAPE clauses, case-insensitive matching, non-default collations and
quantified patterns remain unsupported.

## Reproduction

Run against the pinned PostgreSQL 18.7 build in the project Nix shell.

```sh
make lint test
cargo build --bin squeal && python3 tests/text_like.py
```

The live probe exercises 170 subject and pattern pairs including escaped
wildcards, newlines, combining characters and non-BMP input. It compares
text and binary parameter handling, then creates a filtered unique index,
checks failed builds and multirow writes, and sends COPY in one-byte
chunks. It checks duplicate enforcement after restart using append WAL
and a preallocated WAL with checkpoint interval 1.

All 29 comparisons per layout passed, including 25 SQL statements, two
COPY batches and two extended protocol conversations. Lint, 398 Rust
tests and 22 Python unit tests passed. The standard command ignored six
Rust tests. The full restore, storage and SQL differential suites and
upstream regression schedule were outside this focused run.
