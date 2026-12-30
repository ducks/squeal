# Regression wide-character conversion

Run `cargo build --bin squeal && python3 tests/wide_characters.py && make lint`.

The 40 PostgreSQL comparisons include a full projection over the 56 input
rows from encoding.sql. They check both signed int4 wide units and output
bytes. Additional inputs cover embedded zeros, short sequences, encoding
aliases, and client-only names.

The configured regression module provides these Rust functions. UTF-8 uses
masked payload bits, EUC packs octets, and MULE uses its character set
identifier and payload. An incomplete trailing unit stops conversion.
Single-byte server encodings use one unit per byte. These conversions
are deliberately separate from client encoding validation. The existing
array limit of 10,000 elements applies. Unknown encodings and unsupported
client conversions fail explicitly. The full file still needs procedural
notice handling and multibyte diagnostics.
