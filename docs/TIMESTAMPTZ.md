# Timestamp with time zone

Slice 011b27 implements a distinct `timestamptz` scalar, also spelled
`timestamp with time zone`. Its OID is 1184; stored values and eight-byte binary
parameters/results are signed microseconds since 2000-01-01 UTC. Values retain
an instant, not the original input zone or offset.

## Supported boundary

- Finite instants from 4713-01-01 BC 00:00:00 UTC through
  294276-12-31 23:59:59.999999 UTC, plus positive and negative infinity.
  See [extended zone support](EXTENDED-ZONES.md) for the current boundary.
- Numeric ISO dates and times, at most six fractional digits, optional numeric
  offsets, `Z`, `UTC`, bundled regional zones, and the `epoch` literal.
- Precision 0 through 6, comparisons, ordering, DISTINCT, conditional expressions,
  INSERT, text COPY, and casts involving timestamp, date and strings.
- ISO and Postgres DateStyle output with the session offset or abbreviation.
  Binary output is independent of display settings.
- Real `timestamptz_in(cstring, oid, integer)` registration, parameter validation,
  and checked WAL/checkpoint recovery.

PostgreSQL accepts earlier finite instants. Squeal reports `0A000` for otherwise
valid values below the supported UTC lower bound. Invalid PostgreSQL binary
timestamp ranges and rounding to the exclusive upper endpoint report `22008`.
Unsupported syntax is not a compatibility pass. Invalid-input diagnostics are
qualified separately by SQLSTATE where messages differ.

## Conversion timing

| Operation | Conversion context |
| --- | --- |
| Unknown SQL literal assigned/cast to timestamptz | Parse/prepare timezone |
| Text-format parameter declared OID 1184 | Bind timezone |
| Runtime string, date or timestamp cast | Execute timezone |
| Text result formatting | Current session timezone |

Prepared SELECT revalidation retains its original binding timezone. It does not
reinterpret a literal after a settings change. Runtime casts still use the
execution context. Prepared INSERT retains its bound expressions. COPY uses the
settings active for that COPY; settings commands cannot run during COPY input.

Mixed timestamp/date comparisons convert using the execution timezone only
after strict NULL checks. NULLIF retains its left operand's SQL type. IN retains
each comparison group's parsed unknown timestamp literal separately. Stable
timezone casts execute after sequence effects in INSERT rather than being
evaluated early as immutable expressions.

Los Angeles uses pinned IANA 2026f TZif data from the PostgreSQL 18.7 reference
build and Jiff 0.2.46 with host timezone discovery disabled. See
[data provenance](../data/timezone/README.md). There is no runtime PostgreSQL
dependency or process-global TZ mutation. A spring gap uses the pre-transition
offset; a fall overlap uses the post-transition offset. Historical local mean
time and future recurring transitions are also tested.

## Qualification and remaining work

Differential tests exercise SQL values and metadata, text/binary parameters and
results, Parse/Bind/Execute zone changes, DST, COPY, transaction settings, casts
and unsupported bounds. Storage tests kill and restart the server through WAL
and checkpoint paths, then change output zones. Recomputed checksums cannot let
invalid stored ranges or precision bypass validation.

Run `nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --timestamptz-only'`.
Full results are recorded in [milestone evidence](../evidence/milestones/011b27-timestamptz.json).

Literal, NULL and CURRENT_TIMESTAMP/now() defaults are supported by the subsequent
[clock-default slice](CURRENT-TIMESTAMP.md). Other clock expressions, arbitrary zones,
AT TIME ZONE, timestamptz arrays, date arithmetic, relative input words, and the
full PostgreSQL date range are separate work. This supplies the actual type and
conversion semantics required by clock expressions; it does not qualify a
complete Discourse import or boot.
