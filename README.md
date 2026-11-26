# Squeal

A relational database in Rust. Going the whole hog.

Squeal will be an independent engine targeting PostgreSQL behavior. PostgreSQL
is the reference implementation and test source, not the execution backend.

**Current state: specifications and project setup only. There is no database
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
```

`make check` validates the specifications and their dependency graph.
`make fetch-upstream` downloads, checksums, and extracts the reference source
under `.cache/`. It does not build PostgreSQL, start a server, or run SQL.
Python is used only for these repository maintenance scripts, through the Nix
shell. The planned database and compatibility runner are Rust.

Next implementation slice: **000-regression-runner**. Build the pinned upstream
client/test tools and prove the runner against an isolated PostgreSQL reference
instance. The first engine milestone then connects with unmodified `psql` and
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
