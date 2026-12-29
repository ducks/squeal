# Report WAL sync accounting and transaction status cache activity

System statistics must reflect native transaction and storage activity.
Count synced frames and bytes across WAL layouts. Cache recently read transaction status pages with write-through updates and bounded LRU eviction. Assign a virtual identity independent of XID allocation for the current transaction lock.
Counters are process-local. WAL uses delta records with no full-page images. Status pages read the in-memory history. Virtual transaction visibility covers the current transaction only.

Run `cargo build --bin squeal && python3 tests/runtime_stats.py` against PostgreSQL 18.7.
Compare 19 view observations, 22 advisory lock checks and 56 transaction identity checks against PostgreSQL. Exercise status page eviction and invalidation.
