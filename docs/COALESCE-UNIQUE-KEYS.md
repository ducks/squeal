# Unique keys with an integer fallback

Two category indexes scope a name or a folded slug by parent ID.
When the parent is NULL, `COALESCE(parent_category_id, '-1'::integer)`
produces the same key as a stored parent ID of -1. This takes effect
before deciding whether to skip a key under NULLS DISTINCT. Other
nullable columns still use the index's NULL policy.

Slice 011b108 accepts an int4 column and one int4 literal, including
the explicitly cast strings emitted by pg_dump. It persists a sorted
list of key positions and typed fallback values. On recovery the
engine validates each position, source type and resulting key set.
Arbitrary expressions, other types and nonconstant fallbacks remain
outside this slice.

## Reproduce

Run inside the project Nix shell.

```sh
cargo build --bin squeal && python3 tests/coalesce_unique.py
make lint test
```

The 38 live statements and two fragmented COPY probes matched PostgreSQL
18.7 across four restart configurations covering both WAL layouts and
checkpoint intervals 1 and 1000. The tests exercise generated names,
multiple fallback positions, partial slug uniqueness, duplicate builds,
atomic batch rejection and rollback. The combined unchanged dump result
is tracked in [index replay](INDEX-REPLAY.md).

Lint passed with 397 Rust tests passing, six ignored and 22 Python tests passing.
