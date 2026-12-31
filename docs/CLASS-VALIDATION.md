# Built-in operator class validation

`amvalidate` checks method and family membership, support slot coverage,
strategy uniqueness, operand types, Boolean search results and ordering
families in the pinned catalog. Existing extension validation takes priority.
The validator covers immutable built-ins. It does not verify function bodies,
implement all PostgreSQL diagnostics or support arbitrary dynamic classes.

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/class_validation.py && make lint'
nix-shell --run 'cargo test --bin squeal reject_broken_class_links'
```

All 177 built-in results, the invalid-class filter and NULL behavior matched
PostgreSQL 18.7. The Rust test exercises missing strategies and procedures,
an unresolved operator, a mismatched method and an unknown OID.
