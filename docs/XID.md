# Transaction identifier types

The modern transaction functions and the legacy txid API share session
transaction identity, status history and snapshot visibility. xid accepts
unsigned 32-bit identifiers and equality tests. xid8 accepts unsigned
64-bit identifiers, order comparisons, min and max, B-tree and hash indexes.
Casting xid8 to xid retains the low 32 bits. Binary scalar parameters and
results use network byte order. pg_snapshot and txid_snapshot share the
same bounded codec, with different SQL types for the expanded identifiers.

Status history is process-local with at most 65,536 completed transactions.
It is lost at restart. Snapshot identifiers follow the existing positive
signed 64-bit limit and each snapshot permits 8,192 active entries.
Binary arrays of the new scalar types remain unsupported.

tests/xid.py covers both peers, completion and disconnect, visibility,
snapshot expansion, unsigned limits and indexed data. The unmodified
PostgreSQL xid and txid scripts both pass independently.
