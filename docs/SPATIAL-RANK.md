# Spatial ranking

The engine assigns rank using the first position of each peer group
after ordering. It supports a single key, either an input column or a
projected binary expression. Partitions, multiple keys and frames remain
unsupported. Rank queries on plain tables and CREATE TABLE AS use the
stored table row limit and retain byte limits.

The SP-GiST path gathers matching entries and orders their exact distances
before returning rows. This requires materializing candidates. NULL
distances sort last by default. The window executor handles peer groups
and final output ordering separately.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/spatial_rank.py`
and `python3 tests/row_number.py` in the project Nix shell. PostgreSQL 18.7
matched 24 rank observations and 26 row number observations. The pinned
unchanged polygon script passed in a fresh native database with the
regression module configured and no prerequisite scripts. The standalone
probe used `PYTHONPATH=tests python3 /tmp/run-module.py polygon` locally.
This probe does not qualify the full schedule.
