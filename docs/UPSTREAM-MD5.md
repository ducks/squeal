# Standalone MD5 compatibility audit

The PostgreSQL 18.7 schedule lists md5 in the stage with strings.
The complete file contains fourteen independent SELECTs. Seven pass
untyped literals to the text overload and seven use explicit bytea casts.
Each compares a lowercase hexadecimal result to the RFC 1321 test vector
and aliases the boolean result. There are no fixture tables, external
modules, earlier statement dependencies, or setup commands.

Both engines ran the original file in fresh UTF8 databases without
test_setup. The verified pg_regress and psql binaries used the unchanged
primary md5.out. This run does not cover the alternate OpenSSL FIPS
error outputs. The negative controls each appended a marker only to a
disposable expected output copy. Each failed and earned zero credit.

The scalar functions use the same RustCrypto md-5 dependency as
[unique expression keys](MD5-UNIQUE-KEYS.md). Untyped inputs default to
text. Explicit bytea arguments supply the original bytes, including NUL.
Both overloads propagate SQL NULL. This slice covers functional
compatibility and leaves other digest functions and general pg_proc
discovery open.

## Reproduction

Use a verified, unmodified reference build in .cache/reference.

```sh
cargo build
make lint test
python3 tests/md5_function.py
python3 tests/md5_unique.py
python3 tests/reference_runner.py ReferenceRunnerTest.test_md5_standalone_reference_and_squeal
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --profile md5
```

The scalar suite matched 33 PostgreSQL observations including parameter
inference, binary values, UTF8, views, overloaded regproc names and
invalid calls. The unique index suite matched 30 comparisons. Lint,
427 Rust tests and 24 Python tests passed. Six Rust tests were ignored.

Clean revision `066d59f` reports and output hashes are recorded in
[the milestone evidence](../evidence/milestones/021-upstream-md5.json).
