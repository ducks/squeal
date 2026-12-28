# Integer partition routing

A native range-partitioned table with one integer key accepts partitions
declared with FOR VALUES FROM (lower) TO (upper). Bounds are half open.
Inserts through the parent route by key and stage each child in one
candidate catalog. A gap, null key, capacity error or invalid index
prevents publication of all the staged rows.

A normal parent scan reads the children through inheritance. ONLY reads
the empty parent. Recovery checks bounds, child descriptors and row
placement. Direct child writes, default partitions, range expressions,
child triggers and multi-key routing are outside this path. The paired
cases are in tests/range_routing.py.
