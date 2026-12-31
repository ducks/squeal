# PL/pgSQL RETURN QUERY

Run `cargo build --bin squeal && python3 tests/return_query.py` and `make lint` in nix-shell.

Twelve observations matched PostgreSQL 18.7, including function creation before the source exists, changing rows, wrong output types and a failed multi-function DROP that leaves the first function intact. The test compares rows and SQLSTATE.

The supported block contains one RETURN QUERY SELECT over tables or joins, with named outputs and no input parameters. Binding takes place when the FROM source is planned. Procedural loops, multiple RETURN QUERY statements and nested table functions remain outside this slice. The upstream file still requires the parallel changes for inserts and joins.
