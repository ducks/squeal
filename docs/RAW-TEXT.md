# Regression module text datums

Run `cargo build --bin squeal && python3 tests/raw_text.py && python3 tests/regress_module.py && make lint`.

All 75 raw text and 77 existing regression module observations matched the
pinned PostgreSQL server. Tests include persistence with the configured
module, byte round trips and truncated character diagnostics. For failed
queries the comparison checks error fields, rows and tags. Constant errors
can arrive before column metadata on PostgreSQL. The unchanged encoding
file still differs on wide-character conversion, procedural code and hints.

Only the operator-configured regression module exposes the corruption-test
constructors. They use a distinct byte-backed datum for malformed or NUL
text. Ordinary input still validates UTF-8. Length and bounded substring
stop at boundary NULs, while reverse visits every character. Wire output
preserves the original bytes on UTF-8 connections. Higher-level diagnostic
rendering can replace malformed sequences. Opening a store containing these
test values requires the module. This does not generalize malformed input
to all text functions or non-UTF-8 client encodings. The raw regex path
supports first-match replacement without flags and a 256 KiB input limit.
