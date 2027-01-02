# Resolve allocated table row types in explicit casts

Resolve a relation with an allocated descriptor in the cast parser. The existing composite coercion validates arity and types for row literals and whole-row aliases. Both CAST and postfix syntax use this path.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in scalar_filter_functions nested_row_functions relation_row_casts whole_row_functions row_filter_names row_target_projection row_filter_functions routine_column_types row_returning_sql overpaid_record
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

On the combined stack through 1044, 11 comparisons matched per WAL layout. All listed suites, lint and unchanged test_setup passed. Unchanged test_setup and misc both passed in fresh Squeal run pair-fbEjRD. The output of misc matched the reference run pair-reference-1g0J5F byte for byte.

## Limits

Only allocated public descriptors are included. Relation types without a registered row descriptor remain unsupported.
