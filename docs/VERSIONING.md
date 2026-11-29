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

There is no published Squeal release yet. Cargo's `0.0.0` is an unpublished
package placeholder (`publish = false`), not Squeal's release number. Cargo
requires a three-component package version; the first packaging slice must
document its mapping to Date-Ver without treating those components as semantic
compatibility promises. Do not invent a release date just to replace the placeholder.

SQL compatibility, wire compatibility and storage-format versions are documented
separately. A Date-Ver increase alone does not imply any of them are compatible.
