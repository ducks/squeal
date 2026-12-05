# Text COPY input

Slice 011b8 implements simple-query `COPY table [(columns)] FROM STDIN` with
PostgreSQL's default text format: tab-separated fields, backslash escapes and
`\N` for NULL. Qualified public targets use ordinary relation resolution.

```sql
COPY public.topics (id, title) FROM STDIN;
1	First topic
2	A title with an escaped\ttab
\.
```

The example can be sent through unmodified psql. The server sends CopyInResponse,
accepts CopyData split at arbitrary byte boundaries, and completes on CopyDone.
LF, CRLF and CR line endings are supported with consistent-style checks.
Octal/hex escapes, escaped delimiters and newlines, UTF-8, empty strings, NULLs,
and PostgreSQL's terminal backslash behavior are tested independently.

## Atomicity and limits

COPY owns the normal serialized transaction while receiving input. It buffers at
most 8 MiB, decodes at most 10,000 rows, and uses existing typed INSERT binding,
assignment validation and catalog memory limits. Each protocol frame retains
the existing 1 MiB limit and 30-second read deadline. This is bounded ingestion,
not an unbounded streaming importer or a throughput benchmark.

No rows become visible before all data passes validation. In autocommit mode,
COPY publishes and syncs durable storage before acknowledging success. Inside
BEGIN, CopyDone leaves changes uncommitted until COMMIT; ROLLBACK discards them.
CopyFail, malformed rows, type errors, disconnect and process death before
completion do not publish a partial batch. A storage synchronization failure
returns an error without a COPY success tag and poisons the database, following
the existing uncertain-commit policy.

## Supported boundary

Only the default text format through simple Query is implemented. COPY TO,
CSV, binary COPY, options, server files/programs and extended-protocol COPY
remain unsupported. Omitted columns receive NULL because column defaults are
not yet implemented. Constraints, defaults, sequences and missing column types
remain separate import gates; this does not qualify restoring the Discourse dump.

Errors are checked for SQLSTATE and atomicity, not full PostgreSQL diagnostics
or timing parity. Bounded buffering means most row errors are reported at
CopyDone rather than as soon as PostgreSQL encounters the row. Input encoding
is checked over the entire buffered batch before decoding, including any bytes
after an inline end marker. Successful wire comparisons use real expression
projections on both servers to avoid existing table-origin metadata and
COALESCE typmod-folding gaps; expected frames are not stripped or normalized.

## Validation

```sh
nix-shell --run 'make test lint test-storage test-wire test-extended-wire test-named-wire test-transactions test-settings-wire'
nix-shell --run 'make test-sql'
nix-shell --run 'python3 tests/sql_differential.py --copy-only'
```

Qualification passed: 113 Rust tests, 15 Python tests, all 1,058 existing SQL
comparisons, 19 exact COPY success conversations and stored-value comparisons,
12 error-code/atomicity cases, explicit commit/rollback and one unmodified psql
COPY script. Storage (31), simple wire (14), extended wire (23), named wire (18),
transactions (7) and settings (18) pass. The real Ruby pg.copy_data operation
and ActiveRecord readback match PostgreSQL. Evidence includes checkpoint/WAL
recovery, disconnect and an injected storage sync failure.
See [the milestone report](../evidence/milestones/011b8-copy-text-input.json).
PostgreSQL remains the independent reference process, never the execution
backend. The whole upstream suite was not rerun; the score remains 2/235.
