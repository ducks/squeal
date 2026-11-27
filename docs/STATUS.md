# Implementation status

Updated 2026-11-27. Runner merged as `6d910f9`; wire-session work on
`feat/wire-session`.

- Target: PostgreSQL 18.7, official archive SHA-256 verified.
- Rust runner inventories all 235 tests with schedule stages, conservative
  prerequisites and known Squeal blockers.
- Reference standalone boolean: passed unchanged without test_setup.
- Full reference schedule: **235/235 passed unchanged**.
- Squeal serves typed integer SELECT expressions over PostgreSQL protocol 3.0.
- Squeal upstream passes: **0**. Tables, transactions and storage are not implemented.

Full reference artifacts:
`evidence/runs/1795745627637598652-1747041-reference/`.
Raw runs and built tools remain local ignored artifacts.

## Validation

Wire-session slice: `nix-shell --run 'make test-wire && make test && make lint'`.
Ten TCP integration tests pass, including actual pinned psql, protocol 3.2
downgrade and minimum-version rejection, SSL/GSS rejection, typed rows, SQL error
recovery, UTF8 errors, independent sessions, 64-connection cap, fragmented and
coalesced frames, invalid lengths, early EOF, unsupported major versions and
startup parameters. Four Rust tests and six bootstrap tests pass; formatting
and Clippy pass. SIGTERM shuts down the listener and active sessions cleanly.

The wire milestone does not implement cancellation, extended queries, persistence
or the runner's data-directory interface. These limitations are documented in
the wire scope; the whole unchanged boolean milestone remains slice 002.

Reference runner validation:

```sh
nix-shell --run 'make test && make lint && make test-reference'
nix-shell --run 'cargo run -- run --engine reference --profile core --timeout-secs 180'
```

Nine spec validations, six bootstrap tests, three Rust tests, formatting and
Clippy pass. Twelve integration cases cover unchanged boolean under hostile
connection settings, deliberate output mismatch, missing executable, startup
exit/timeout, wrong version, fixture tampering despite a rewritten manifest,
connection timeout/refusal, mid-regression timeout, server crash and SIGTERM.
The first expanded run exposed a readiness race: TCP acceptance preceded SQL
readiness. The runner now retries only PostgreSQL's explicit startup response;
the affected boolean and crash cases were rerun after this correction.

## Scope and remaining limitations

[Dependency audit](DEPENDENCIES.md) records conservative schedule requirements,
the standalone boolean audit and unsupported facilities. Minimal independent
prerequisites for the other 234 tests are not claimed. The original schedule
preserves concurrency restrictions as well as ordering.

Every run checks the archive checksum and compares the complete regression
fixture inventory and contents with that archive. A regenerated local manifest
cannot bless modified SQL or expectations. Compiled tool hashes and versions
are recorded, but this does not verify the provenance of every compiled server
instruction. Nixpkgs itself is not yet pinned.

The reference build passes an absolute SHELL path to pg_regress for Nix. It does
not change upstream SQL or expected output. Reports distinguish reference runs,
negative controls and future Squeal runs. Passing the reference suite establishes
the harness baseline, not engine compatibility or production readiness.
