# Evaluate hash partition membership with PostgreSQL support functions

The unchanged hash_part test passed after test_setup. Thirty-one paired checks include seeded integer and text inputs, nulls, SQLSTATEs and variadic calls. Root and child DDL covers equal moduli. [Hash routing for writes](HASH-ROUTING.md) is covered by slice 659. Expression keys remain unsupported.

Run `cargo build --bin squeal && python3 tests/hash_partitions.py` and
`make lint test` inside nix-shell.
