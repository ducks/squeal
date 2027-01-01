# Temporary COPY input

Simple-query COPY FROM resolves the target before accepting STDIN frames
or opening a server file. An unqualified temporary table shadows a public
table of the same name. Explicit pg_temp and public names choose their
respective catalogs. The input plan carries that choice through decoding.

The session stages the insert in its temporary catalog, including command
IDs and index updates. Errors discard the partial rows. Savepoint rollback,
transaction rollback and ON COMMIT DELETE ROWS use the existing temporary
table lifecycle. Session data stays out of durable storage.

The file path passes through the same checks as permanent table input.
A scratch file must be a direct child created by this server and pass
the existing descriptor verification. The 8 MiB and 10,000 row limits
still apply. Switched roles, extended-protocol COPY and binary input
remain unsupported. Error checks cover SQLSTATE and atomicity. This
comparison does not establish complete COPY diagnostic parity.

PostgreSQL 18.7 matched 37 observations including source CSV records with
embedded line endings, scratch CSV import, STDIN, malformed text markers,
omitted defaults, savepoints, a failed batch, session isolation and
ON COMMIT DELETE ROWS. Native checks rejected unregistered and nested
scratch paths, and verified that only the permanent rows survived restart.
The existing CSV, source directory and encoding round-trip suites matched
25, 31 and 15 comparisons respectively.
Temporary tables, keys and input encoding matched 41, 10 and 35 checks.
The temporary table test now compares the visible rows after COPY and
checks that a private COPY sentinel stays out of both WAL layouts. Lint passed.

```sh
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/copy_temp.py && python3 tests/copy_csv.py && python3 tests/copy_directory.py && python3 tests/copy_roundtrip.py'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'python3 tests/temp_tables.py && python3 tests/temp_keys.py && python3 tests/copy_encoding.py'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'make lint'
```
