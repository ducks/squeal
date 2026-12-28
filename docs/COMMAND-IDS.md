# Command identifiers on temporary heaps

Each session tracks a command counter and an insertion and deletion pair
table for temporary writes. Tuples from a previous transaction store the
deleting command number. An update or delete of a version inserted in the
same transaction stores an index into the pair table. Equal pairs share an
index. cmin exposes that raw header using the PostgreSQL cid type.

Rolling back to a savepoint restores row contents and visibility, while
keeping physical header writes on the restored versions and the heap
allocation high-water mark. Ending a transaction discards the pair table
and forgets insertion ownership. The server retains at most 200,000
headers per temporary table and 100,000 pairs per transaction within
the existing catalog memory budget.

A temporary cursor projecting both ctid and cmin reads its saved data
with the physical header visible at fetch time. A cursor cannot combine
temporary and permanent sources. FOR UPDATE supports direct projections
from one table. Transaction ownership already holds the database mutex
through commit, providing coarser exclusion than PostgreSQL row locks.
Locking reads consume a temporary command number without overwriting cmin.

Coverage is limited to session-local headers, temporary writes and locking
reads. This does not implement command IDs on durable tables or full
PostgreSQL MVCC. See tests/command_ids.py for differential cases.
