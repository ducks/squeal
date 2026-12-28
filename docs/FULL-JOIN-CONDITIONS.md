# Apply residual predicates to full joins

The merge key requires integer or OID equality. Additional conditions are evaluated within each equal group, and unmatched rows on either side survive. Seven PostgreSQL comparisons exercise null keys, duplicate matches and rejected pairs.

Run `cargo build --bin squeal && python3 tests/full_join_conditions.py` and
`make lint test` inside nix-shell.
