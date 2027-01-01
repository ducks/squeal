# INSERT target counts

During INSERT preparation Squeal resolves the relation and column names,
then checks the first row against the target list. A short row with
explicit columns points at the first target missing its value. An extra
expression points at the first excess value. A row expression with the
expected field count also produces PostgreSQL's hint about extra
parentheses. Later rows must match the width of the first row.

Omitting the target list still allows fewer values than table columns.
Omitted trailing columns take their defaults. An explicit DEFAULT counts
as one expression. The engine checks the full batch before publishing rows.

## Reproduction

Run in the Nix shell with the pinned PostgreSQL 18.7 reference build.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/insert_arity.py
make lint
```

All 17 observations matched PostgreSQL 18.7. Lint passed. The comparison
covers SQLSTATE, error messages, character positions and
hints over simple queries and named Parse requests, including multibyte
input and reordered targets. It also checks for leaked rows and compares
successful inserts with defaults.

## Limits

The scope is VALUES with simple column targets. Subfield and array targets,
errors during source expansion and precise locations for INSERT SELECT
projections remain separate work. These comparisons do not qualify the full
upstream insert file.
