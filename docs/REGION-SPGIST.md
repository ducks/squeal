# Region SP-GiST

A single box or polygon key is partitioned on low and high X and Y in
rotation. Each probe maps the region predicate to a conservative coordinate
range. The executor checks the original condition for each surviving
tuple, including polygon overlaps that need an exact shape test. A bitmap
scan visits the resulting positions in heap order.

Stored metadata describes the method, column and index name. Tree storage
is charged by row count, invalidated on write and rebuilt during recovery.
This implementation uses a native balanced k-d tree. PostgreSQL page
layout and page split behavior are outside this slice. NaN bounds and
other key types are unsupported.

Run `make lint test` and `cargo build --bin squeal && python3 tests/polygon_operators.py`
in the project Nix shell. The differential checks exercise both scan
modes on PostgreSQL 18.7 and Squeal, including post-build inserts,
updates and deletes. The restart check reopens the native store and
compares the indexed count with the reference. The unit test verifies
pruning and duplicate retention on 1,026 keys.
