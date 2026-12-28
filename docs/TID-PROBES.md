# Multi-point TID scans

A single native heap scan can probe a constant CTID equality, an IN list,
or an array of addresses compared with equality using ANY. For OR, each
alternative must provide an address condition. An AND arm may use one
condition to find candidates and recheck the full filter on each match.

The executor orders and deduplicates probe keys before seeking the live
heap directory. Missing keys and null alternatives match no rows. Array
inequality uses a sequential scan with the original filter. EXPLAIN uses
the same access decision as SELECT. These paths require literal keys,
one relation and no grouping, windowing or explicit sort.

See tests/tid_probes.py for PostgreSQL comparisons.
