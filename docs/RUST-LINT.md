# Rust toolchain and lint

Slice 415 declares Rust 1.86 as the supported minimum in Cargo, matching the
[release toolchain](20261227.md). This lets Clippy check suggestions against
the language and standard library available to contributors on that compiler.

On Rust 1.99.1 the original 202 diagnostics included 172 collapsible conditionals,
13 divisibility checks and eight slice chunk conversions. The suggested let
chains and newer integer and slice APIs require a newer compiler than 1.86.
Declaring the minimum left nine diagnostics. The existing strict lint target
passes on both compilers without lint exemptions.

The code changes move large payloads behind boxes in the protocol, portal,
view cursor and storage readers. This trades extra heap allocations for smaller
enum values. Storage encoding and wire messages are unchanged. The UUIDv7
clock uses a compare-and-exchange loop to keep the same monotonic reservation
rule on both compilers. Index analysis handles the optional routine without an
unwrap and the vector parameter test borrows its input.

## Reproduction

Run from the repository root. The second command uses the local Nix store path
for the release compiler. On other hosts substitute the corresponding nixpkgs
checkout supplying Rust 1.86.0.

```sh
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test && make test-wire test-extended-wire test-named-wire test-view-queries test-view-join-boundaries && python3 tests/portal_startup.py && python3 tests/sql_cursors.py && python3 tests/uuid_functions.py'
TMPDIR=/tmp nix-shell --run 'make test-storage'
```

These checks concern compiler compatibility and existing behavior. They add
no files to the PostgreSQL compatibility score. Allocation costs have not been
benchmarked.

The combined run passed 481 Rust tests (six ignored), 26 Python unit tests
and 56 wire tests. The view checks included the serialized query kernel and
the join boundary suite. The live comparisons passed 31 portal startup and
90 SQL cursor observations, plus 85 UUID observations on each WAL layout.

The wide join fixture previously expected an error for a 512-column SELECT.
Both the pre-branch release binary and this branch returned 512 columns,
consistent with the projection limit introduced in 31b661e1. The updated
fixture checks all values against PostgreSQL and preserves separate failures
for 513 projected columns and 513 source columns.

All 205 storage tests passed, including recovery and fault injection.
