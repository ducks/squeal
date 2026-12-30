# Multirange routine inference (472)

Exact and compatible polymorphic families now track the component range as
well as the element type. This preserves range identity when finding a
registered multirange and rejects incompatible element promotion. Scalar
PL/pgSQL return expressions accept exact range and multirange parameters.

Run against the pinned PostgreSQL 18.7 reference with

```sh
cargo build --bin squeal
python3 tests/multirange_polymorphism.py
python3 tests/range_polymorphism.py
python3 tests/range_outputs.py
python3 tests/routine_integration.py
python3 tests/custom_multiranges.py
make lint
```

The multirange test compares 50 observations including 39 unchanged
statements from the polymorphism and output parameter sections of
`multirangetypes.sql`. It compares protocol metadata, rows, command tags
and errors. Three calls repeat after reopening native storage. Custom
range results use text because user-defined OIDs are allocated locally.

This covers scalar bodies and the existing SQL output parameter forms.
General PL/pgSQL blocks and arrays of multiranges remain separate work.
The focused comparison does not qualify the whole upstream file.
