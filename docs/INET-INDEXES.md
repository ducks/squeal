# Network prefix scans

Ordinary inet indexes support single containment predicates in either
orientation. The B-tree scan seeks the network address and ends after its
last host, retaining the original containment filter to check prefix lengths.

GiST inet_ops packs ordered address ranges into pages. SP-GiST partitions by
address family and successive bits, keeping shorter prefixes separate.
Both store the original key for index-only retrieval and support a column on
the left of << or <<=. Other predicates can use ordinary filtering. The
derived pages rebuild from the current table snapshot on invalidation.
Short sorts on network keys use PostgreSQL's median-of-three partition rule.

Run python3 tests/inet_indexes.py with a built server to compare IPv4 and
IPv6 plans, address payloads, heap rows and mutations against PostgreSQL.
