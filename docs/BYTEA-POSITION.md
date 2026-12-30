# Binary POSITION

For bytea, POSITION returns the first matching byte offset counted from
one. An empty needle matches at one even in an empty haystack. A missing
needle returns zero and NULL inputs propagate. The parser already reverses
the SQL argument order for the underlying pg_catalog.position call.

A bytea operand resolves an unknown literal or parameter on the other side
to bytea. Two unknown operands still resolve to text. Mixing bytea with
typed text or an integer raises 42883. The text overload continues to count
Unicode characters and bit strings retain their own search path.

The executor uses `memchr::memmem::find` to search directly in the two byte
slices, including embedded zero and non-UTF-8 bytes. Cargo now declares
memchr 2.8.3 directly, reusing the version already in Cargo.lock. Procedure
name output covers the bytea and bit overload OIDs along with text.

## Verification

Run with the pinned PostgreSQL 18.7 installation.

~~~sh
TMPDIR=/tmp nix-shell --run 'cargo build --offline --bin squeal && python3 tests/bytea_position.py && python3 tests/euc_kr.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
~~~

PostgreSQL 18.7 and Squeal matched on 808 POSITION observations, including
the seven unchanged statements from strings.sql lines 389–397. The five
bytea statements previously raised 0A000. Three prepared forms compare
parameter descriptions and 786 binary executions covering every possible
single byte, a two-byte match across a boundary, empty and absent needles,
NULL and oversized needles. Additional statements compare typed errors,
procedure names and row-dependent searches.

The encoding suite matched 39 observations and all 8,836 EUC_KR pairs,
including 609 unmapped pairs. This verifies the POSITION block and the
existing text path. The rest of strings.sql remains a separate compatibility
target. The existing bytea input, parameter size and query limits still apply.

Strict lint passed with Rust 1.86.0 and 1.99.1. The server unit binary
passed 480 tests with six ignored.
