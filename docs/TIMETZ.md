# Time with time zone

Spec 102 covers input, storage, ordering, extraction and wire encoding.
The value stores microseconds since local midnight (including 24:00) and
seconds east of UTC. Ordering uses the UTC clock without wrapping at
midnight, breaking ties by seconds west of UTC. The wire format is a
big-endian i64 local time followed by i32 seconds west.

The time parser accepts explicit numeric offsets, default fixed abbreviations
and constant-offset zone names. It resolves dated America/New_York and
America/Los_Angeles times with Jiff using the pinned TZif files. Missing
zones use the session timezone. Other changing named zones, dynamic
abbreviations, timetz arrays and general temporal arithmetic remain outside
this slice. The existing 1024-byte time input limit and precision 0 to 6 apply.

Run `python3 scripts/time-zone-names.py` after building the pinned PostgreSQL
18.7 reference to regenerate the offset table and copy America/New_York from
its public-domain IANA 2026f data. The New_York file has SHA-256
`d7f2206b3a45989fc9ad63d558922532fa7352280d5f87176bf1db79cb1d1fa9`.

## Verification

```sh
cargo build --bin squeal
python3 tests/timetz.py
python3 tests/time_input.py
python3 tests/time_extract.py
make lint test
```

The comparison passed all 98 queries including the first 50 statements of
the unchanged timetz.sql through date_part, nine protocol conversations
(including malformed clock and offset fields), and restart reads.

With REF pointing to the pinned PostgreSQL reference build and PORT to a
fresh Squeal server's loopback port in database regression, the standalone
probe is reproducible with the following command.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing timetz
```

On this branch alone pg_regress reports a failure. The first 277 lines of
timetz.out match byte for byte. The first difference is the CREATE VIEW
statement using AT LOCAL. Timezone projection and view deparsing are separate.

The catalog cases in `make test-sql` include OID 1266. The targeted run of
`catalog_cases.check_protocol` passed all 14 PostgreSQL comparisons and
verified the native inventory.
