# System column privileges

The bootstrap descriptor supplies the attribute number. Each live pg_attribute
snapshot reads the ACL for that relation and attribute, including grants on
pg_proc and pg_authid. The descriptor generator never copies reference ACLs.

Run `cargo build --bin squeal`, `python3 tests/init_privs.py`,
`python3 tests/catalog_sanity.py` and `make lint test` inside nix-shell.
All 39 privilege observations including restart and nine catalog checks matched.
