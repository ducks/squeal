# Expose bootstrap attributes and primary keys for registered catalogs

Nine paired checks, 15 catalog observations and unchanged misc_sanity passed. Regenerate the descriptors with python3 tests/bootstrap_catalog.py against a fresh pinned cluster. Bootstrap metadata describes the registered catalogs. Shared dependency coverage is limited to user table ownership. Large object and replication origin DDL remain unsupported.

Run `cargo build --bin squeal && python3 tests/catalog_sanity.py` and
`make lint test` inside nix-shell.
