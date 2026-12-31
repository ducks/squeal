# Table and index partition trees

pg_partition_tree enumerates a subtree in breadth-first order. It reports
the actual parent of the starting node even below the root. The level is
relative to the starting node. pg_partition_root and pg_partition_ancestors
follow the same catalog links. Ordinary inheritance, including inheritance
between zero-column tables, has no partition root.

Integer range partitions may be subdivided by a single smallint or integer
LIST key, with one value per child. Empty partitioned branches are retained.
An insert into the root must route successfully through every level.

CREATE INDEX ON ONLY defines the parent B-tree without automatically
building child indexes. ALTER INDEX ATTACH PARTITION checks table ancestry,
key layout and ordering before publication. A parent index is valid when
every child has a valid matching attachment. Matching primary indexes are
also recognized. [Automatic recursive builds](PARTITION-OPTIONS.md) support
simple ordered keys on existing partitions. Expression-key attachment
and independent removal of attached indexes are outside the supported subset.

Run python3 tests/partition_tree.py after building squeal for restart,
routing, hierarchy and validity comparisons with PostgreSQL.
