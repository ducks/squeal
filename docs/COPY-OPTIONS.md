# COPY input options

COPY FROM accepts a DEFAULT marker in text or CSV input. The decoder
records field positions before unescaping text and distinguishes quoted
CSV strings from unquoted markers. The insert planner validates defaults
before opening COPY input, even for an empty stream. A marker on a column
without a default reports SQLSTATE 22P04.

ON_ERROR ignore counts a row once if its type conversion raises a supported
data exception. Malformed input, constraint failures and filter failures
still abort the statement. The WHERE expression runs on each converted row
with defaults applied, before row triggers and constraint checks. The import
tracks input bytes, source, skipped rows and excluded rows for the writer.
The skipped-row notice uses the transaction's diagnostic channel.

The 34 observations matched PostgreSQL 18.7, including defaults on text,
CSV and temporary tables, marker escaping, the two skipped-row notice forms,
atomic errors, file input, rollback, NULL predicates, option validation
and the COPY FREEZE error for a partitioned table. The seven related COPY
suites also passed.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && cargo build --bin squeal && python3 tests/copy_options.py && make lint'
TMPDIR=/tmp nix-shell --run 'for t in copy_match copy_temp copy_temp_roundtrip copy_export copy_directory copy_encoding copy_roundtrip; do python3 tests/$t.py || exit 1; done'
```

The input remains bounded by the original COPY limits. Sequence-backed
defaults, filters on generated columns and volatile filters are unsupported.
FREEZE remains unsupported on regular heaps. ON_ERROR covers conversion
errors in SQLSTATE class 22. It does not implement REJECT_LIMIT or per-row
verbosity. This slice alone does not pass the full upstream copy file.
