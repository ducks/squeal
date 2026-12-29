# Four-argument width_bucket

Squeal resolves numeric and double precision calls to an int4 bucket.
The first bound is inclusive in either direction. Values past the last
bucket need a checked count increment. Decimal evaluation searches for the
first boundary beyond the operand using exact products. Floating evaluation
halves inputs when their span overflows and caps rounded interior results
at the last bucket.

With the pinned PostgreSQL 18.7 tools in `.cache/reference`,
`nix-shell --run 'cargo build --bin squeal && python3 tests/width_bucket.py'`
matched all 24 checks. The probe compares successful wire frames and error
SQLSTATEs, messages and transaction status. It covers reversed bounds, NULL,
NaN, floating infinities, count overflow, extreme spans, overload selection
and values separated by less than one float8 step.

The four-argument function retains the existing decimal size limits on
intermediate results. Numeric infinities and the threshold-array overload
remain unsupported. The LATERAL VALUES example in numeric.sql also needs
outer column resolution. The full numeric regression remains open.

`nix-shell --run 'make lint'` passed formatting and failed Clippy on existing
warnings with the NixOS 26.11 toolchain, including deprecated fetch_update
in uuid.rs. No diagnostic referenced the new width_bucket module.

The default Rust test stack overflowed in the Unicode nesting test.
`TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'`
passed 475 Rust tests with six ignored and all 26 Python tests.
