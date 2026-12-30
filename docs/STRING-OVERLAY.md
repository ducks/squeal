# Text and binary overlay

Run `cargo build --bin squeal && python3 tests/string_overlay.py && make lint`.

The live PostgreSQL 18.7 comparison matched all 29 observations, including the
seven unchanged statements in strings.sql. Tests exercise multibyte characters,
binary and bit values, negative lengths, insertion beyond the end, zero starts,
NULL and signed position overflow. They compare result metadata on success,
rows, command tags and error diagnostics. Error response timing is outside
the comparison.

Text positions count Unicode scalar values. Bytea positions count octets.
For the bytea probes, escape encoding keeps nonzero ASCII controls intact,
doubles backslashes and prints zero and high bytes as octal escapes. The
existing 32 MiB encoded output limit applies. Other formats beyond hex and
escape remain unsupported. Full strings.sql still has unrelated differences.
