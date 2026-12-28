# Create series snapshots under delegated schema privileges

An owner can materialize a query without receiving subsequent INSERT privileges.
Check schema CREATE rights, persist scoped series snapshots and preserve per-role owner INSERT defaults. Allow prepared constant series and report ordered schema drop dependencies.
Support integer series and owner INSERT defaults in explicitly named user schemas. General writes to scoped tables remain unsupported.

Run `cargo build --bin squeal && python3 tests/scoped_ctas.py` against PostgreSQL 18.7.
Compare eighteen observations through delegated creation, denial, prepared execution, reconnect and cascade.
