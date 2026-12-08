# Pinned timezone data

`Los_Angeles` is the compiled TZif file from the pinned PostgreSQL 18.7
reference installation, built from its `src/timezone/data/tzdata.zi`.
That source identifies itself as IANA tzdata **2026f**, public domain.

SHA-256: `200d05754f6d83a371cf408d7085125797657b3b0bebeba1e508cffe86a3e5c8`

Source: `.cache/postgresql-18.7/src/timezone/data/tzdata.zi`.
Built artifact:
`.cache/reference/install/share/postgresql/timezone/America/Los_Angeles`.
The reference build and archive checksum are governed by `upstream.toml`.

Squeal reads these bytes through Jiff 0.2.46 with system timezone/database
features disabled. Runtime queries do not invoke PostgreSQL, read host zoneinfo,
or change process-global TZ. UTC requires no zone data.
