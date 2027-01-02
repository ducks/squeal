# Temporary LIKE compression

Temporary tables that copy a public definition can include its compression
policy. A direct pg_attribute scan now includes session-local attributes
alongside public attributes, using the current catalog snapshots. The
combined rows observe the usual catalog byte and row limits. Indirect
metadata access through views and subqueries remains unverified.

In nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal && python3 tests/temporary_like.py && python3 tests/like_compression.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 39 temporary table observations
and nine compression comparisons. The original combined build omitted
the compression argument on the public-to-temporary copy path.
