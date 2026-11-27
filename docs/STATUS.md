# Implementation status

Recorded 2026-11-26. Bootstrap merged to main as `a52def6`; active implementation
branch: `feat/regression-runner`.

- Source target: PostgreSQL 18.7, official archive SHA-256 verified.
- Reference tools built locally under `.cache/reference` using Nix.
- Pinned parallel_schedule contains 235 test entries, all included in reports.
- Rust runner: implemented, slice 000 still in progress.
- Reference boolean baseline: passed unchanged, 1 selected test, 234 not run.
- Squeal engine: not implemented. Squeal upstream passes: **0**.

Baseline artifacts:
`evidence/runs/1795735614243200193-1352069-reference/`.
Raw runs and built tools are local ignored artifacts, not committed evidence.

## Validation

```sh
nix-shell --run 'make test && make lint && make test-reference'
```

Passed: nine spec validations, six bootstrap tests, three Rust tests,
formatting and Clippy, and ten real-process reference integration tests.
The reference checks exercise unchanged boolean with hostile ambient connection
settings, deliberate output mismatch, missing server, startup exit, startup
timeout and wrong build version. Additional checks cover a delayed PostgreSQL
connection, killing the server during pg_regress, SIGTERM cleanup, and modified
expected output with a regenerated local manifest. Rust process tests cover
timeout reporting and killing descendants after their leader exits.
Each run retains a report, including failures.
Reference runs never count as Squeal passes.

## Dependency audit and remaining work

`boolean.sql` creates and drops BOOLTBL1 through BOOLTBL4, uses built-in types
and operators, and needs neither test_setup tables nor regress.so. Running
this complete unchanged file successfully in a fresh database confirms the
initial standalone target.

Other schedule entries remain explicitly unaudited. A text scan flags possible
C helper dependencies; it is not a transitive dependency analysis. Preserve
upstream scheduling when trying the full suite. Its test_setup stage creates
shared tables, imports fixtures and loads C helpers.

The runner verifies the archive checksum and compares all regression fixtures
and their inventory directly against that archive on each run. Rewriting a
local manifest cannot bless edited SQL or expected output. This verifies the
test inputs, not the provenance of every compiled server instruction.

Before closing slice 000: add explicit connection-refusal and mid-regression
timeout coverage and finish prerequisite classification. The full reference
schedule has not been validated. Toolchain
paths and versions are recorded, but nixpkgs is not yet pinned.

The first build exposed a Nix shell-path issue: pg_regress requires an absolute
SHELL when compiled. The build script now supplies it without modifying any
upstream SQL or expected output.
