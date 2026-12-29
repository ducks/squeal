# Relation names in IN lists

When the left side has an explicit regclass cast and at least two list
elements are all untyped literals, the scalar array uses regclass elements.
The resolver looks up their identities in the search path and tracks each
dependency for prepared plans. Membership uses OID equality. Mixed lists,
implicit assignment and COPY retain their previous restrictions.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/regclass_in.py'
```

Nine membership comparisons matched PostgreSQL 18.7. The adjacent suite
matched 39 conversations and 33 parameter and error phases, checked five
SQLSTATE cases and six identity lifecycle cases. The new stale-list check
verified Squeal rejects a dropped dependency until reprepare. PostgreSQL
instead replans and reports the missing name. The unchanged create_misc
file requires separate inherited column and catalog work.
