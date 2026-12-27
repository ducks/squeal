# Date-Ver

Squeal follows Jake's Date-Ver specification in `~/dev/date-ver/DATE-VER.md`.
Release identifiers describe the release date, not compatibility guarantees.

- Use daily granularity: `YYYYMMDD`, based on UTC.
- The first release on a date uses the bare date. Additional releases use `.1`,
  `.2`, and so on, without leading zeros.
- Prereleases use dot-separated identifiers, such as `20261129.alpha.1`.
  Keep the separator consistent; do not mix dots and hyphens in identifiers.
- Use the canonical identifier for release names and Git tags, without a `v`
  prefix. Dates must be real calendar dates.
- Cut a release branch, validate the artifact, merge with `--no-ff`, then tag and
  publish. Merging an implementation slice does not itself create a release.

The canonical release identifier lives in `VERSION`. Cargo requires three
components, so the package maps YYYYMMDD to YYYYMMDD.0.0 and YYYYMMDD.N
to YYYYMMDD.N.0. For example, 20261227 maps to 20261227.0.0. The package
remains unpublished on crates.io. The release target accepts daily and
same-day releases only.

From a clean release branch, run `make release` in the project Nix shell.
It packages the committed tree with a fixed UTC timestamp, builds the
extracted source using Cargo.lock, checks `squeal --version` and exercises
a real wire query. The source archive and SHA-256 file are written under
`dist/`. Verify that the merged tree matches the tested tree before tagging.
Publish the archive and checksum together on GitHub.

SQL compatibility, wire compatibility and storage-format versions are documented
separately. A Date-Ver increase alone does not imply any of them are compatible.

## 20261227 verification

With Rust 1.86, `make release` built the extracted source with locked
dependencies. The binary reported `squeal 20261227` and returned 42 over a
loopback connection. Verify the archive with
`cd dist && sha256sum -c squeal-20261227-source.tar.gz.sha256`.

`make lint test test-topic-queries test-wire test-extended-wire test-named-wire`
passed lint, 423 Rust tests (six ignored), 24 Python tests, 168 topic query
observations and 55 wire tests. See the [release notes](20261227.md) for
build instructions and limitations.
