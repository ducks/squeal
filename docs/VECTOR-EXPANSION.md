# Parallel array expansion

Top-level unnest targets expand by ordinal position after WHERE. An
empty or null input contributes no positions and shorter inputs are
padded with nulls. The executor supports one input source or a constant
projection. It uses the existing lateral row and memory budgets. Catalog
int2vector and oidvector values expand in storage order, including in FROM.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/vector_expansion.py && python3 tests/multirange_unnest.py && python3 tests/lateral_input_info.py
make lint
```

The 14 expansion checks compare PostgreSQL 18.7 rows, tags, labels, type
OIDs, widths and modifiers. Squeal omits source relation and attribute
numbers in RowDescription, so the comparison excludes those fields.
The pinned index collation check at opr_sanity.sql line 1422 matched.
Two other index queries now encounter a cross join limit. Grouped
projections, windows, multiple input sources and nested set-returning
expressions remain unsupported for this path.
