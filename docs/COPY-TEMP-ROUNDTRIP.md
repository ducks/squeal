# COPY round trips through temporary tables

COPY TO and COPY FROM use a shared CSV dialect. A table export can
include a quoted header, and the import can validate that header against
its own column list. Temporary targets use session storage. The scratch
file remains subject to the [file access checks](COPY-SCRATCH.md).

The integrated comparison matched 31 observations against PostgreSQL 18.7.
It checked the bytes written by both servers, command tags, embedded line
breaks, null and empty fields, custom quote and escape characters, modern
and legacy options, rollback and a rejected header followed by an unchanged
destination. The [header](COPY-MATCH.md), [temporary table](COPY-TEMP.md)
and [export](COPY-SCRATCH.md) suites run separately.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/copy_temp_roundtrip.py && make lint'
TMPDIR=/tmp nix-shell --run 'cargo build --release --locked --bin squeal --bin squeal-regress'
TMPDIR=/tmp nix-shell --run 'target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600'
```

On 8b4560dc the unchanged copy file differed by 96 added and removed lines,
down from 208. Three fresh runs with test_setup gave identical output to
the full schedule. The [milestone](../evidence/milestones/634-copy-roundtrip.json)
records the exact driver, validation commands and output hashes.

The first remaining mismatch concerns partition attachment when child
columns have a different physical order. Other gaps include COPY progress
reporting, FREEZE, DEFAULT, expression partitioning, foreign tables and
unpopulated materialized views. The copy file remains a failure.
