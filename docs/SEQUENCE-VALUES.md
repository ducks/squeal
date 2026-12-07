# Direct sequence value calls

Slice 011b19 adds a bounded effectful query plan for a single direct SELECT call
to nextval, setval, currval or lastval, with an optional output alias. Arguments
are literal sequence names, integer/boolean values or SQL NULL. A direct parsed
plan executes through the session rather than treating sequence functions as
pure expressions or executing them during Parse/Describe/Bind.

General expressions, sequence defaults, parameters, regclass syntax, FROM/WHERE,
ordering and other SELECT clauses remain unsupported for these calls. Current
SELECT execution is not yet qualified for volatile expressions in those contexts.
Internal sequence generations are not advertised as PostgreSQL relation OIDs.

## State and durability

Every sequence has a stable internal identity and last-value/is-called state.
Identity reservations survive rollback, so a dropped or aborted sequence cannot
lend its identity to a new object with the same name. Session currval/lastval state
is separate from transactional catalog state and disappears on reconnect.

For an existing committed sequence, allocation publishes a clone of the committed
catalog containing only sequence state changes. It never publishes the transaction's
working table rows or DDL. The working sequence view is kept consistent with those
updates. A sequence created in the current transaction remains provisional: its
values disappear with its definition on rollback. Commit preserves published
sequence state rather than overwriting it with an older working copy.

The existing checksummed full-catalog WAL and checkpoints provide durability.
Successful durable state publication syncs before acknowledging the operation;
uncertain storage failures poison further operations until restart. This favors
correctness over throughput and does not add a separate sequence journal.
PostgreSQL may skip ahead after crash because it logs sequence reservations;
crash tests qualify Squeal's acknowledgement guarantees, not identical post-crash
numbers between engines.

Legacy definition-only catalogs require explicit identity/state migration before
accepting connections. New-format state is validated rather than silently reset.
The database-wide transaction lock remains: independent concurrent sequence
allocation while another session holds that lock is not supported yet.

## Semantics and remaining limits

Bounds and cycling use checked arithmetic. A first nextval returns START; an
exhausted noncycling sequence fails. setval with is_called=false leaves the next
nextval at the supplied value and does not update session currval. setval with
is_called=true updates currval, but does not by itself establish lastval; nextval
does. Strict NULL calls do not consume values.

Prepared calls do not allocate before Execute. PostgreSQL can automatically
replan a named statement after dropping and recreating its sequence; Squeal's
stale-identity handling is qualified separately and must never silently mutate
the old object's state through a reused name.

Squeal rejects a prepared call whose sequence identity was removed with 0A000;
the client must prepare it again. This is a documented gap from PostgreSQL's
automatic replan. Session value caches hold at most 1,024 identities, including
dropped sequences; exceeding that limit fails with 54000 before changing values.
Reconnecting clears this session cache.

Qualified pg_catalog function calls and public sequence names, including quoted
identifiers containing dots, are supported. Numeric regclass inputs, database
qualification and name components longer than 63 bytes are explicitly unsupported.

[Sequence defaults](SEQUENCE-DEFAULTS.md) extend this allocator to INSERT.
Complete regclass binding, dynamic catalog discovery,
ownership/dependencies, ALTER/restart, temporary/unlogged sequences and CACHE
above one remain separate work. Full Discourse import/replay/boot is unqualified.

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --sequence-values-only'
nix-shell --run 'make test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
```

Results, exact limits and retained hashes are in
[the milestone report](../evidence/milestones/011b19-sequence-values.json).

Post-creation ownership is now qualified in [slice 011b22](SEQUENCE-OWNERSHIP.md).
The earlier scope statements above record the original implementation boundary.

Slice [011b24](REGCLASS.md) adds explicit regclass literal arguments and checks
numeric identities against real sequences. See that document for supported casts,
namespace bounds and the distinct stored-reference semantics.
