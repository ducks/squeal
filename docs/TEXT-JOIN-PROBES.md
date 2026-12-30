# Text join probes

Run `cargo fmt && cargo build --bin squeal && python3 tests/comma_joins.py && python3 tests/cross_join.py && make lint` in nix-shell. All 29 comma join observations and 14 cross join comparisons matched PostgreSQL 18.7. Lint passed.

The executor can probe text and name equalities after safe integer comparisons. Duplicate matches retain multiplicity. Nullable keys with residual terms and fallible prefixes retain conservative execution. The candidate and memory limits still apply.

Running pg_regress on test_setup, expressions and opr_sanity reduced cross join limit errors in opr_sanity from 14 to three. The file still fails with multi-table joins and gaps in catalog coverage.
