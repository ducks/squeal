# Aggregate definition diagnostics

Slice 559 validates aggregate definitions before attempting installation.
It parses the legacy `basetype` form and modern typed argument lists, including
`(*)`, and checks support functions against registered signatures. Moving
transitions must agree on strictness, serialization and deserialization must
come as a pair, and aggregate transitions cannot require an implicit runtime
conversion. The latter check covers integer widening and specialization of
SQL functions with compatible polymorphic arguments.

## Evidence

The following commands ran in the Nix shell against PostgreSQL 18.7 and a
separate native server.

```sh
cargo build --bin squeal
python3 tests/aggregate_ddl_errors.py
python3 tests/aggregate_ddl.py
make lint
```

Lint passed. All 22 prior error cases and 23 new cases matched. The new comparisons include
severity, SQLSTATE, message, detail, hint and position for both warnings and
errors. These checks include missing aggregate comments, mixed-case option
warnings, invalid support functions, routine-kind conflicts and moving
aggregate failures.

The unchanged `create_aggregate` file still fails in an isolated in-memory
run. The command below ran against a fresh Squeal database named
`regression` with the pinned regression module and UTF-8 encoding. The
number of added and removed lines in a zero-context diff against the pinned
expected output fell from 121 to 83. This diagnostic gives no upstream credit.

```sh
base=$PWD/.cache/core-reference
src=$base/postgresql-18.7/src/test/regress
LC_ALL=C TZ=UTC "$base/build/src/test/regress/pg_regress" \
  --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" \
  --expecteddir="$src" --dlpath="$base/build/src/test/regress" \
  --host=127.0.0.1 --port="$port" --user=squeal_regress \
  --dbname=regression --encoding=UTF8 --use-existing create_aggregate
diff -U0 "$src/expected/create_aggregate.out" "$out/results/create_aggregate.out" \
  | tail -n +3 | grep -c '^[+-]'
```

## Remaining scope

Valid user aggregate installations still fail explicitly with SQLSTATE
`0A000`. Persisting aggregate definitions and comments, executing aggregate
calls, resolving dependencies on drop, composite arrays, variadic and
ordered-set aggregates, and psql aggregate listings remain open. Signature
resolution covers the registered builtins and bounded SQL functions. It
does not implement general PostgreSQL overload resolution.
