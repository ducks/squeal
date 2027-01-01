# Inline storage and heap allocation

Slice 649 adds SET STORAGE PLAIN for text and bytea columns on ordinary
heaps. New values use a four-byte length header, four-byte alignment and
inline payload bytes. Switching between PLAIN, EXTERNAL and DEFAULT
preserves existing row locations. The policy is visible in pg_attribute
and persists across restart.

The heap model uses 8 KiB pages. After alignment, the tuple limit is
8,160 bytes. For a non-null integer and a plain text column the payload
can occupy 8,128 bytes. An oversized INSERT or UPDATE fails with SQLSTATE
54000. The allocator limits the free-space reservation to allow a large
tuple on a nearly empty page, while still requiring space for the full
tuple and its line pointer.

Both pg_relation_size forms report modeled main heap allocation in bytes.
A dense table caches its last page and occupied bytes so a later append
can extend that calculation. Tables with stored tuple locations use
their saved allocation. The parser also accepts a parenthesized SELECT
as the source of an INSERT, with or without a target column list.

## Verification

Run from the repository root in the Nix shell with the pinned PostgreSQL
18.7 reference build. [Milestone 649](../evidence/milestones/649-plain-heap.json)
records the integrated commands, output hashes and focused script.

```sh
cargo build --bin squeal
python3 tests/plain_heap.py
python3 tests/heap_options.py
python3 tests/external_storage.py
python3 tests/toast_catalog.py
python3 tests/dbsize.py
python3 tests/vacuum_truncate.py
python3 tests/vacuum_parallel.py
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --release --locked --bin squeal --bin squeal-regress
target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600
```

The 46 focused comparisons matched PostgreSQL, including tuple IDs,
page boundaries, the largest fitting text row, oversized text and bytea,
policy rollback, restart, named parameters and invalid fork diagnostics.
The unchanged large-tuple block in insert now matches. The next failure
is a composite type containing an array field. The complete insert and
insert_conflict files still fail.

## Limits

Squeal persists logical values in its native storage format. Placement
models heap and overflow pages without PostgreSQL compression or a
free-space map. Default storage for long values, mixed wide attributes,
and page reuse after churn can differ. Other relation forks are
unsupported. Ordinary B-tree sizes still reflect native index allocation.
