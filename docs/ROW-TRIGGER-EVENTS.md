# Row trigger events

Unconditional row triggers support BEFORE and AFTER INSERT, UPDATE and
DELETE, in event combinations. Names determine firing order. BEFORE can
suppress a row. AFTER sees retained rows in write order and ignores the
return value. The interpreter binds TG_OP, TG_WHEN, NEW for inserts and
updates and OLD for deletes. RAISE NOTICE supports scalar arguments.
COPY sends notices before each corresponding data frame and after CopyDone.

The interpreter still excludes assignments, statement triggers and modifying
the replacement row. Referencing the prior image on UPDATE is unsupported.
The existing conditional BEFORE INSERT OR UPDATE OF form remains separate.
At most 128 notices can be buffered per command. Each formatted notice is
bounded by the trigger body budget plus trailing literal text.

Run `nix-shell --run 'cargo build --bin squeal && python3 tests/row_trigger_events.py && python3 tests/copy_returning.py && python3 tests/trigger_writes.py && make lint test'`.
The paired runs matched 21 trigger checks, 13 COPY checks and 56 existing
trigger comparisons including four restarts. Rule handling remains separate.
