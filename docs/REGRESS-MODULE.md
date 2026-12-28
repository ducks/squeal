# Regression module

The regression runner supplies the absolute path to the manifest-verified
PostgreSQL 18.7 regress.so with the server option `--regress-module`. The server
reads the configured file once to identify pg_finfo names. LOAD resolves that
preloaded mapping. No SQL-supplied filename is opened and no external code
runs. Ordinary server sessions without this option reject C declarations.
Restarting a store with these declarations requires the same mapping.

Six strict exports have native Rust implementations. The binary coercion
check covers ordinary built-in implicit binary casts. Domains and dynamic type
classes are incomplete. Expanded record operations support anonymous ROW
values, including field extraction with the current output settings. Named
composites and arbitrary PostgreSQL modules remain unsupported.

The unchanged test_setup script passed in the debug runner with
`target/debug/squeal-regress run --reference-build .cache/core-reference --engine squeal --server target/debug/squeal --profile test_setup`.
The create_function_c script also exercises three-argument regexp_replace
with default flags. After `cargo build`, `python3 tests/regress_module.py`
matched 27 observations against PostgreSQL including alias calls, null fields,
out-of-range indexes, missing symbols and DROP FUNCTION.
`python3 tests/query_regex.py` and `python3 tests/sql_functions.py` matched
18 and 53 observations respectively.

The PGLZ exports implement bounded compression with the always strategy
and decompression with complete or partial output checks. Input to compression
and requested decompressed output are limited to 4 MiB. History searches
have a separate work limit. SQL supports hex and escape decoding, bytea
length and DROP FUNCTION with a unique name. The expanded
`python3 tests/regress_module.py` suite matched all 59 observations,
including exact compressed bytes, overlapping copies and invalid references.
Unchanged compression_pglz passed with pg_regress against a fresh store.
