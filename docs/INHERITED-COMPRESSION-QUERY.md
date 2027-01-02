# Resolve compression eligibility across inherited heaps

Resolve each projected attribute through the child column mapping.
All scanned heaps must agree on whether compression is possible.
Mixed policies and historic storage policy reconstruction remain
unsupported.

Both WAL layouts matched all 9 live PostgreSQL observations. Tests
included the SQL engine call-site fix from slice 1067. A combined
replay of slices 982 through 992 with that fix passed test_setup,
compression_pglz and compression. The pinned compression_1.out
alternative matched byte for byte. The subsequent create_table_like
test still differed. Evidence is in pair-Di5jDB under evidence/runs.

For the focused replay, start the server on a free local port with
the pinned regression module and data directory, then run

```sh
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
LC_ALL=C TZ=UTC "$base/build/src/test/regress/pg_regress" \
  --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" \
  --expecteddir="$src" --dlpath="$base/build/src/test/regress" \
  --host=127.0.0.1 --port="$port" --user=squeal_regress --dbname=regression \
  --encoding=UTF8 --use-existing test_setup compression_pglz compression create_table_like
```

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/inherited_compression_query.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
