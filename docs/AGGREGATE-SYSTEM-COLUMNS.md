# Aggregate catalog tuple identity

Squeal gives each row of its immutable pg_aggregate catalog a distinct
tuple offset on logical page zero. The table OID is 2600. Physical
locations are local to the engine and may change when the inventory
changes. Neither system column appears in wildcard expansion.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/aggregate_catalog.py && python3 tests/operator_kinds.py
make lint
```

The live comparison checked all 74 descriptors and 182 linked procedures,
including qualified wildcard expansion, relation OIDs, non-null ctids
and one-to-one tuple self-joins. All 12 selected PostgreSQL 18.7
opr_sanity statements matched, including the three projecting ctid.
The operator suite covered 22 observations. This does not add system
columns to other catalog tables or supply missing aggregate signatures.
