# Path closure

The path text codec retains every point and stores the open or closed
flag in the outer delimiters of its canonical representation. `isopen`
and `isclosed` read the flag. `popen` and `pclose` change it on the result
value. Closing a path adds no point, and identical endpoints do not imply
closure. All four functions return NULL on NULL input. Prepared statements
infer a path parameter for each unary function.

```sql
SELECT isopen('[(0,1),(0,1)]'), pclose('[(0,1),(0,1)]');
SELECT popen('((5,7))');
```

The first expression returns true. The two path results are
`((0,1),(0,1))` and `[(5,7)]`. The existing geometry limits apply,
including 10,000 points per path and 1 MiB per value. Binary path I/O
and other path operations are outside this slice.

## Validation

With the pinned reference available in the Nix shell, run

```sh
make lint test
cargo build --bin squeal
python3 tests/path.py
python3 tests/discovery_geometry.py
```

The path suite matched 35 PostgreSQL 18.7 observations including NULLs,
function identities, parameter inference, repeated execution, error
positions, filtering and updates read back after a Squeal restart. The
geometry input suite matched 77 observations.

The unchanged `path.sql` creates its own table and uses built-in path
operations. The standalone comparison used a fresh Squeal store started
with `--database regression` and the pinned reference build. Set `PORT`
to the loopback listener port and `REF` to the absolute build root.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing path
cmp "$OUT/results/path.out" "$TESTS/expected/path.out"
```

The standalone file passed. Both outputs had SHA-256
`514740b2601a38de07db787ea6608d6b9f45ceb2ec38e25e819a558548f0f6ea`.
This comparison does not qualify the rest of the schedule.
