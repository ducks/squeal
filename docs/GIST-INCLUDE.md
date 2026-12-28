# GiST box payloads

The packed R-tree stores box envelopes and optional fixed-width integer
payloads. When the key and payloads cover the table, the executor reconstructs
the row from the index before checking containment or overlap. A write
invalidates the derived tree. Recovery rebuilds it from the stored descriptor.

`cargo build --bin squeal && python3 tests/gist_include.py` compares 20
observations with PostgreSQL 18.7 including metadata, EXPLAIN, NULLs,
mutations and native restart. Both index build orders in the unchanged
index_including_gist script match. Concurrent DDL, column alterations and
exclusion constraints remain separate work.
