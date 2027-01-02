# Upstream largeobject prerequisite

The PostgreSQL 18.7 largeobject script compares imported objects using
`fipshash(bytea)` from test_setup. It creates its own tables and large
objects. The source data, server file roots and psql client come from
the regression harness.

The unchanged test_setup and largeobject pair passed on fresh PostgreSQL
(pair-reference-5PBHrz) and Squeal (pair-J51VYS) instances. Both outputs
matched byte for byte. The SHA-256 of largeobject.out was
`f124af7792de62956ddd82b919095c292c348e1a747b06a34a03bd04d519d5e4`.
The Squeal binary through slice 1254 had SHA-256
`693bdebd6e043cd23f474c7a238e17effcc0f8db48cb00a128e722d5c42618f1`.

Full schedule credit requires test_setup and largeobject to pass in the
same Squeal run. The PostgreSQL comparison is independent evidence.
Neither run measures durability or isolation.

## Reproduction

Run in `TMPDIR=/tmp nix-shell` from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
mkdir -p evidence/runs
(
set -eu
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
out=$(mktemp -d "$PWD/evidence/runs/pair-reference-XXXXXX")
echo "$out"
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup largeobject
)
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
cargo test --bin squeal-regress
make lint
```

All 17 runner unit tests and lint passed.
