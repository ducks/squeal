# TRUNCATE statement triggers

A table can attach BEFORE and AFTER TRUNCATE statement triggers to a
zero-parameter PL/pgSQL trigger function. Each phase processes a table's
triggers in name order. All BEFORE triggers run before any table is cleared.
The AFTER phase runs after all target tables are cleared. SQL reads and
inserts operate on the staged catalog. Exceptions discard staged table changes.

The supported trigger variables are TG_OP, TG_WHEN, TG_LEVEL, TG_TABLE_NAME,
TG_NAME, TG_NARGS and zero-based TG_ARGV. Arguments must be string literals.
Local declarations accept bigint. EXECUTE accepts a dynamic SELECT built with
text, concatenation and quote_ident, storing the first row of a single integer
column into a local. INSERT accepts VALUES with supported scalar expressions
and no RETURNING or conflict clause. Row triggers cannot issue these SQL
commands. Mixed event lists with TRUNCATE, arbitrary dynamic writes and
general PL/pgSQL remain unsupported.

## Evidence

Run from a Nix shell with PostgreSQL 18.7 built locally.

```sh
cargo build --bin squeal && python3 tests/truncate_trigger.py
python3 tests/row_trigger_events.py
make lint
```

All 27 statement-trigger observations and 21 row-trigger checks matched PostgreSQL.
The focused comparison checks both trigger phases, quoted table names,
argument indexing, an empty target, trigger removal, explicit rollback and
an exception that aborts the statement after audit writes. This covers the
trigger behavior used in truncate.sql. A full regression-file pass requires
separate validation.
