# Store box payloads in GiST and SP-GiST covering indexes

Covering spatial scans must retain included boxes and SQL nulls through mutations.
Build typed payloads alongside snapshot search structures. Map obsolete rtree declarations to GiST and reject unsupported INCLUDE methods.
Covering scans require a box key and integer or box payloads.

Run `cargo build --bin squeal && python3 tests/spatial_payloads.py` against PostgreSQL 18.7.
Compare 26 observations covering supported methods, rejection, mutation and recovery.
