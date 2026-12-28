# TID range scans

A single native table with a CTID equality can seek a specific live tuple.
With enable_seqscan off, an upper bound, lower bound or both can use a
Tid Range Scan. A sorted directory pairs physical addresses with row
positions. Binary searches preserve inclusive and exclusive boundaries
without incrementing extreme offsets. Only matching rows are copied
from the snapshot. EXPLAIN reads the same scan and bound expressions.

A comma-separated LATERAL subquery can count a second native table's
CTIDs using one qualified inequality against the outer CTID. For each
outer tuple the executor seeks the inner bound and reads its live row
count from the sorted interval. No Cartesian product is allocated.
Other LATERAL shapes remain unsupported.

Scrollable SQL cursors support PRIOR, FIRST and LAST. EXPLAIN can inspect
the underlying SELECT of a cursor declaration without opening the cursor.
The text substring expression supports one required captured group with
fixed-width context, or the whole match in a pattern without captures.
The existing regex pattern and work limits apply.

Run tests/tid_ranges.py and tests/sql_cursors.py for comparison with the
pinned server, including sparse inner tables and reversed inequalities.
