# Comparison operator links

The bootstrap owner can register public bigint comparisons backed by int8eq,
int8ne, int8lt, int8gt, int8le or int8ge. The operator registry is part of the
transactional catalog. Adding a commutator or negator sets the corresponding
reverse reference. Dropping the operator clears references in remaining rows.
Validation rejects missing or inconsistent reverse references on restore.

The pg_operator projection covers these user definitions and the six built-in
bigint comparisons. Its ctid is a position within the generated relation.
Arbitrary infix execution, shell operators and other signatures remain outside
this DDL implementation.

Run `cargo build && python3 tests/operator_links.py` in nix-shell. The checks
compare built-in references, self-links, negators, rollback and removal with
PostgreSQL. The upstream drop_operator script checks for dangling links.
