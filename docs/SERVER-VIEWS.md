# Expose native extension availability and system configuration views

Clients need typed catalog rows to inspect available extensions and server configuration.
Publish the loopback trust policy, native build settings and installation state for supported extension versions. Invalidate availability on installation.
Native build keys and extension inventory differ from PostgreSQL. File configuration, user maps, prepared transactions and replication receivers have no producers and expose typed empty views.

Run `cargo build --bin squeal && python3 tests/server_views.py` against PostgreSQL 18.7.
Compare 44 descriptor, identity and row observations with PostgreSQL across restart and verify extension installation in the native catalog.
