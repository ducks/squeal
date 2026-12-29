# Persist statistics targets on B-tree expression keys

Expression keys have their own statistics targets. Payloads and direct references reject target changes.
Bind integer addition expressions and expose persisted targets in pg_attribute.
Only ordinary B-tree expressions and numeric positions are supported. Target-driven histogram sampling remains separate work.

Run `cargo build --bin squeal && python3 tests/index_statistics.py` against PostgreSQL 18.7.
Compare 14 observations covering target changes, overflow and restart.
