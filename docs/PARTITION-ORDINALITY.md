# Ordinal partition lookups

Slice 1002 implements WITH ORDINALITY for partition ancestor and
tree lookups. The 1-based bigint column follows function output order.
Aliases and correlated arguments work in scalar subqueries, including
the CASE form used by psql for the parent trigger. Lateral references
to an earlier sibling table remain unsupported on this path.

Lint passed. Six new observations, 35 existing partition lookups and
45 nested partition checks per layout agreed with PostgreSQL. The
trigger metadata portion of the psql description belongs to 1003.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/partition_ordinality.py
python3 tests/partition_lookup.py
python3 tests/deep_partitions.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
