# Folded floating literals in plans

Use the normal cast evaluator on numeric and integer literals converted to floating types during plan rendering. Leave nonconstant expressions, including volatile calls, unevaluated.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in explain_floating_casts explain_sequence_projection explain_project_set expression_plans explain_series series_targets ordered_project_set
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 12 comparisons matched per WAL layout. All seven suites, lint, test_setup and int8 passed. Focused limit and tsrf differed by 12 and 515 lines.

## Limits

Only the supported integer and numeric literal conversions are folded. The development replay supplies two ordinary indexes independently.
