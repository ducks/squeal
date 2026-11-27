# Implementation status

Recorded 2026-11-26. Active branch: `feat/regression-runner`.

- Target: PostgreSQL 18.7, official archive SHA-256 verified.
- Rust runner inventories all 235 tests with schedule stages, conservative
  prerequisites and known Squeal blockers.
- Reference standalone boolean: passed unchanged without test_setup.
- Full reference schedule: **235/235 passed unchanged**.
- Squeal engine: not implemented. Squeal upstream passes: **0**.

Full reference artifacts:
`evidence/runs/1795745627637598652-1747041-reference/`.
Raw runs and built tools remain local ignored artifacts.

## Validation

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
