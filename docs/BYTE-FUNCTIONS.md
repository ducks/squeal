# Bytea access, checksums and Base64

Slice 498 adds zero-based byte and bit access, byte and bit replacement,
population count, CRC-32 and CRC-32C. Bytea numbers bits from the least
significant bit of each byte. The SQL bit string overloads still use their
own ordering. For untyped input an integer index selects bit, a bigint
index selects bytea and an ambiguous call reports SQLSTATE 42725.

The SHA-224, SHA-384 and SHA-512 functions use the existing Rust sha2
dependency alongside SHA-256. Base64 output wraps complete 57-byte input
chunks at 76 characters. Decoding follows PostgreSQL 18.7 whitespace and
padding behavior, including its treatment of data following a padded group.

The live comparison reads 32 statements from the pinned strings.sql,
including the bytea output setting. Additional probes cover every byte
value through binary parameters, binary results, nulls, index bounds,
ambiguous overloads, regproc names, MIME wrapping boundaries and malformed
input. It checks rows, successful result names and OIDs, parameter types
and diagnostic fields. Squeal may send RowDescription before an execution
error where PostgreSQL rejects a constant during planning. This test
compares error fields without requiring identical message sequencing.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/byte_functions.py && python3 tests/bytea_position.py && python3 tests/bit_regression.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal inventory_functions_execute_and_keep_distinct_identities'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 593 byte function observations and 808 POSITION observations matched
PostgreSQL 18.7. The 33 bit comparisons passed with both WAL layouts.
The function inventory unit and Rust 1.86 and 1.99.1 lint checks passed.

The 32 MiB encoded output cap remains. Other invalid function signatures
can have generic diagnostics. These checks cover a subset of strings.sql
and do not establish a complete script pass.
