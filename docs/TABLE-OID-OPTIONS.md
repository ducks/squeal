# Legacy OID options in CREATE TABLE

Tables in Squeal have no row OID field. CREATE TABLE now accepts
WITHOUT OIDS and explicit false oids values, omitting the obsolete option
from pg_class.reloptions. True and malformed values raise PostgreSQL's
diagnostics. Other options still pass through storage validation.

Live PostgreSQL matched 29 observations per WAL layout across restart,
including temporary empty tables and a durable table with fillfactor.
This covers CREATE TABLE with an explicit field list. CTAS and ALTER TABLE
option handling remain unchanged.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/table_oid_options.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
