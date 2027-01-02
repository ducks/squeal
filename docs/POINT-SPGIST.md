# Point SP-GiST

The balanced spatial partitioner stores points as zero-width boxes.
Searches prune by coordinate, using exact bounds for containment and a
conservative tolerance for point equality. Heap rechecks apply the operator.

The native leaf threshold scales with fillfactor, defaulting to 80 percent.
ALTER INDEX changes the stored setting and invalidates the partition.
REINDEX rebuilds from visible rows. The native tree uses in-memory leaves
and does not reproduce PostgreSQL disk-page layout or vacuum routines.

Run `cargo build --bin squeal && python3 tests/point_spgist.py` to compare
23 observations with PostgreSQL 18.7. The suite covers out-of-bounds options,
maintenance, fractional coordinates, duplicates, NULLs and restart.
