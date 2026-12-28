# Login event triggers

Spec 138 stores login event trigger definitions and links them to
zero-argument PL/pgSQL functions returning event_trigger. Enabled and
always-enabled triggers run in name order before ReadyForQuery. Disabled
triggers do not run. The startup transaction uses ordinary inserts, defaults,
sequence allocation and constraint checks. Notices are sent on success.
An error rejects the connection and rolls back the inserts.

A committed flag avoids taking the catalog lock for connections without
login events. The active database row in pg_database exposes datname and
dathasloginevt. The next ordinary login clears a stale hint when no enabled
event remains. pg_event_trigger records trigger OIDs, ownership, functions
and enabled state.

The bootstrap user can connect with startup options
`-c event_triggers=off` to repair broken login triggers. Squeal's existing
local startup user model is unchanged. This feature provides no authentication
boundary.

## Scope

Each database allows 32 login triggers. Each function supports up to 32
literal RAISE NOTICE statements and single-row INSERTs with explicit
columns, literal values or SESSION_USER. Insert actions require a login
as the bootstrap user. Other event kinds, formatted notices, arbitrary
PL/pgSQL and a complete cross-database catalog remain unsupported.
Whole-table PUBLIC SELECT grants are recorded in relacl for ordinary
bootstrap-owned tables. General role enforcement remains incomplete.

## Verification

After `cargo build --bin squeal`, run `python3 tests/login_events.py`
with the pinned PostgreSQL 18.7 reference. All 47 comparisons matched,
including a restart on Squeal, notice order, failed login rollback,
sequence-backed inserts, disable and re-enable, and cleanup.

The unmodified event_trigger_login regression passed. Set REF to the
pinned PostgreSQL reference and PORT to the port of a fresh Squeal
database named regression.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing event_trigger_login
```
