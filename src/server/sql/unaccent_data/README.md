# Pinned unaccent rules

`unaccent.rules` is copied unchanged from PostgreSQL 18.7,
`contrib/unaccent/unaccent.rules`, using the source archive pinned in
`upstream.toml`. `COPYRIGHT` is copied from that same archive.

These are production transformation data, not expected query responses. The
native Rust implementation applies them to arbitrary input. The live reference
probe verifies byte-for-byte agreement with the pinned source rules.
