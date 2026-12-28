# Check CTAS targets before execution and explain series projections

Duplicate destinations must prevent evaluation even for prepared and analyzed queries.
Carry CTAS options through PREPARE and execute series plans with actual created row counts. Reject nested INTO at its target.
Analyzed CTAS supports simple series projections with timing, summary and costs disabled.

Run `cargo build --bin squeal && python3 tests/ctas_diagnostics.py` against PostgreSQL 18.7.
Compare twelve observations including skipped plans, no-data projections and restart.
