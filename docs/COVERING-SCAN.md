# Execute composite covering probes with inclusive prefix bounds

A row comparison extending beyond an indexed prefix must retain ties until its full predicate runs.
Cache ordered primary entries with payloads on the immutable snapshot. Use exact bitmaps for heap rechecks or emit covered tuples directly. Probe ordinary indexes by full literal equality after VACUUM.
Limit prefix probes to integer keys covering the table and exact scans to simple ordered keys with payloads.

Run `cargo build --bin squeal && python3 tests/covering_scan.py` against PostgreSQL 18.7.
Compare 26 observations through mutation and recovery. Unmodified index_including passed pg_regress.
