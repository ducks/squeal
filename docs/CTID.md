# Heap tuple identifiers

Native single-table scans expose ctid as a six-byte tid value. Wildcards
continue to project only table columns. Direct views can expose ctid, and
single-table DELETE and UPDATE filters can target a particular location.

A dense heap assigns increasing block numbers and one-based offsets using
8 KiB pages, aligned tuple headers, null bitmaps, line pointers and short
text packing. Deleting a row leaves a hole. Updating creates a new location
and a forward link. Both the live directory and the links survive WAL
recovery. TRUNCATE clears them. Directory size counts toward catalog limits,
with up to 100,000 update links per table.

Locations describe Squeal storage. Page boundaries for complex or toasted
values can differ from PostgreSQL. Dead slots are not reused. Rollback
restores allocator state. Inherited scans, joins, RETURNING system columns
and row locking are separate work.

The tests/ctid.py differential test checks 200 rows and two WAL layouts.
It covers page boundaries, view output, aggregates, deletion, updates,
inserts after a deletion, vacuum, rollback, restart and truncate.
