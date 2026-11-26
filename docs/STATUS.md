# Bootstrap status

Recorded 2026-11-26.

- Source target: PostgreSQL 18.7, official archive SHA-256 verified.
- Reference source extracted locally to .cache/postgresql-18.7.
- Pinned parallel_schedule contains 235 distinct test entries.
- Squeal engine: not implemented.
- Rust regression runner: not implemented.
- Upstream tests executed against Squeal: 0; all 235 remain not run.
- Reference-server baseline run: not yet performed.
- Nine implementation specs are planned, not complete.

Validation performed:

```text
nix-shell --run 'make test && make lint && make fetch-upstream'
  9 ARF specs validated, including dependency graph and existing source paths
  6 bootstrap tests passed
  diff whitespace check passed
  cached source archive SHA-256 verified
arf spec list
arf spec show 000-regression-runner
```

Bootstrap tests cover missing dependencies, dependency cycles, completion without
evidence, upstream version drift and corrupt archives. These are repository
maintenance checks, not database compatibility tests.

The source acquisition command preserves an existing extracted tree and says so;
it does not certify that someone has not edited that tree. Slice 000 must verify
inputs for every scored run. No upstream source files are committed here.
