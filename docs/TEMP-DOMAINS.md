# Temporary text domains

A text domain declared in pg_temp lives in the transaction's private
catalog. The parser can resolve an unqualified direct scalar cast there
when the temporary namespace comes first. Qualified function notation
with one argument also uses the local domain. This keeps local identities
out of stored public definitions. A peer cannot use the session type.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_domains.py
python3 tests/temp_routines.py
make lint
```

PostgreSQL 18.7 matched 22 domain and 28 routine observations per
WAL layout. The domain checks include rollback of a drop, violation
details and session isolation. Mixed-registry queries, function
overloads, explicit type qualification in casts and local domains as
stored table columns remain outside this slice.
Lint passed.
