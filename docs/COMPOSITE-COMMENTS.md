# Composite comments

Public named composite types store descriptions under pg_type. Their
attributes use the corresponding pg_class identity and one-based field
number. Catalog validation checks the identities and field bounds.
Removing a type also removes both sets of descriptions.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/composite_comments.py
make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 15 observations each,
including missing types and attributes, restart, NULL and empty-string
removal, and dropping a type with both descriptions present. Lint passed.
Other user type families and schema-qualified nonpublic types remain
outside this slice. The full create_type file still needs custom modifiers.
