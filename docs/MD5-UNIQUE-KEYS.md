# Unique btree keys on md5

Two Discourse media indexes pair a parent ID with `md5((url)::text)`.
Slice 011b101 accepts direct text and varchar columns, optionally cast
to text, in unique md5 keys. The column can also appear as a plain key
or a lower key in a different position. Predicates filter source rows
before key construction.

RustCrypto md-5 reads the UTF-8 bytes and yields the digest, formatted
as 32 lowercase hexadecimal characters for comparison. The staged key
budget charges the result size even for short inputs. NULL stays NULL
under either uniqueness policy. The table retains the original URL.
General function calls and ordinary md5 indexes remain outside this slice.

Recovery validates the stored lists of key positions, rejecting empty,
overlapping, repeated, unsorted, out-of-range or non-text entries.
Existing definitions that omit md5 positions continue to work.

## Reproduce

Run in the project Nix shell.

```sh
make lint test test-unique-indexes test-brin
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-md5-unique-keys/strict --timeout 1800
```

The pinned dump contains 904 explicit index statements, of which 339
are unique. Another 379 primary key constraints have backing indexes.
Strict replay created 361 explicit indexes and stopped at line 34543 on
the timestamp-to-date expression in the Kanban board history index.
The SQLSTATE was 42601, psql exited 3 and the run did not time out.

Lint, 389 Rust tests, 22 Python tests and 202 storage tests passed.
The live suite matched 303 index statements including 30 md5 cases
and 32 stored order checks. Both WAL layouts rejected the 24 corruption
cases. The SQL suite matched 2,074 statements. Known planning differences
remain. The upstream regression schedule was not rerun.
