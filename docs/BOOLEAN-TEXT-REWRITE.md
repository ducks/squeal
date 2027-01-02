# Boolean to text heap conversion

ALTER TABLE converts non-null booleans to their PostgreSQL text form,
stages the replacement rows, invalidates column metadata and checks
unique keys against the new row descriptor. The definition of a partial
index omits redundant casts on the new text column while retaining its
explicit collation. PostgreSQL matched 20 observations per WAL layout
across restart.

The changed field must be independent of index keys and included columns.
General USING conversions, rules, inherited rows and dependent constraints
remain outside this slice.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/boolean_text_rewrite.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
