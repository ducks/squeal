# SQL syntax diagnostics

The tokenizer keeps the original character span of each token. Required
tokens and identifiers now report SQLSTATE 42601 at the offending token,
using the original case, quoting and digit separators. Missing tokens at
end of input point one character beyond the statement. Simple-query
batches retain their offsets into the original message.

The parser also diagnoses unknown statement starts and stray words or
literals after INSERT VALUES rows. Recognized unsupported commands and
unsupported SELECT clauses after VALUES still fail explicitly.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/syntax_diagnostics.py && python3 tests/ctas_diagnostics.py && python3 tests/numeric_input.py'
```

All 36 syntax probes matched PostgreSQL 18.7 for SQLSTATE, message and
character position. The pinned psql client rendered identical output for
both servers, including tabbed and multiline input, truncation and EOF.
The missing DROP RULE relation check matched 42P01. Squeal also rejected
unsupported MERGE and ordered INSERT VALUES with 0A000. The adjacent 12
CTAS observations and 90 numeric input checks matched.

The probes cover generic errors from the errors regression and additional
Unicode, quoted, numeric and multi-statement cases. Query binding, relation
lookup, aggregate and operator diagnostics are separate work. These results
do not establish a complete upstream file pass.
