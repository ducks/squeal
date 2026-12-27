# Deferred primary keys

An inline PRIMARY KEY DEFERRABLE INITIALLY DEFERRED keeps NOT NULL
immediate. Duplicate key values may coexist until an explicit COMMIT or
the Sync ending an implicit extended-query transaction. The server checks
the final row set before it writes the transaction to storage. Failure
discards the working catalog. The index reports indimmediate as false.

INSERT RETURNING * expands the target columns in declaration order.
The extended protocol can therefore return each inserted row before
reporting a conflicting key at Sync. Run tests/deferred_primary.py for
the PostgreSQL comparisons and restart check.

Only the inline, initially deferred form is supported. SET CONSTRAINTS,
deferred foreign keys and deferred ON CONFLICT arbiters are outside
this slice. Operations that validate the entire catalog, including some
DDL, can still reject transient duplicates early.
