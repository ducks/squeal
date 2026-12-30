# Pseudo-type inventory checks

The SQL differential harness had an exact Squeal inventory assertion
that omitted 18 new metadata-only types. The assertion still checks
every supported type in OID order. Two new protocol comparisons select
all pseudo-types from each live engine and compare the text and binary
results, including RowDescription, parameters and values.

Run `cargo build --bin squeal && python3 tests/sql_differential.py` and
`make lint` in the Nix shell. The focused catalog check matched all 16
protocol conversations and the complete 203-type inventory assertion
passed. This checks catalog data and grants no extra upstream passes.
