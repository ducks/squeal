# Squeal

A relational database in Rust. Going the whole hog.

Squeal will be an independent engine targeting PostgreSQL behavior. PostgreSQL
is the reference implementation and test source, not the execution backend.

**Current state: Rust regression runner in progress. The unchanged upstream
boolean test passes against reference PostgreSQL. There is no Squeal database
server yet, and no upstream SQL tests have passed against Squeal.**

The initial compatibility target is PostgreSQL **18.7**, pinned in
[upstream.toml](upstream.toml). This is a deliberate fixed baseline, not a claim
to target the latest PostgreSQL release. Version changes require an explicit
compatibility review.

## Start here

- [Project specification](.arf/SPEC.md)
- [Implementation slices](.arf/ROADMAP.md)
- [Compatibility and evidence rules](docs/COMPATIBILITY.md)
- [Upstream source references](docs/UPSTREAM.md)

`.arf/` is a normal directory tracked alongside the implementation. It is not
an orphan branch or worktree. The TOML records follow the local ARF format;
`arf spec list` and `arf spec show 000-regression-runner` can read them directly.
Do not run `arf init` or `arf sync` here: those commands use ARF's separate-branch
storage model.

## Development

```bash
nix-shell
make check
make fetch-upstream
make build-reference
make test
make lint
make test-reference
cargo run -- run --engine reference --profile boolean
```

`make check` validates the specifications and their dependency graph.
`make fetch-upstream` downloads, checksums, and extracts the reference source
under `.cache/`. It does not build PostgreSQL, start a server, or run SQL.
Python is used for build tooling and integration checks through the Nix shell.
The compatibility runner is Rust; the planned database is also Rust.

`make build-reference` builds the pinned upstream tools locally with two jobs.
Runs own an isolated loopback server and data directory, ignore ambient libpq
connection settings, and retain logs, diffs and a JSON report in `evidence/runs/`.
The runner checks a build manifest and compares the regression fixture tree
directly with the checksum-pinned source archive before execution. `--negative-control`
deliberately changes a disposable expected-output copy and must fail.
`--profile core` selects the entire schedule; it is not yet validated.
Run commands from this repository root. The first implementation targets Linux.

Active implementation slice: **000-regression-runner**. Finish failure-path
coverage and source/dependency auditing before marking the runner complete.
The first engine milestone then connects with unmodified `psql` and
passes a whole, unchanged upstream SQL regression test through `pg_regress`.

## Scope

Compatibility and correctness are separate obligations. Matching regression
output does not establish transaction isolation, crash recovery, operational
safety, extension compatibility, or PostgreSQL data-directory compatibility.
Those require their own tests and explicit scope statements.

No production deployment, package publication, or name-availability claim is
part of this bootstrap. PostgreSQL source remains under its upstream license;
retain its notices if any code or fixtures are redistributed. Squeal's own
license has not yet been selected.
