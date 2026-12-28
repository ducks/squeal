# Resolve time zone catalogs from pinned transition data

Zone names and abbreviation offsets depend on both session settings and the transaction timestamp.
Pack deduplicated TZif data and abbreviation rules from the PostgreSQL 18.7 installation with scripts/pack-timezones.py. Read transitions through Jiff and use the POSIX tail after the last recorded transition when boundary validation disagrees. Preserve interval equality when counting distinct offsets.
The supported session zones remain UTC and America/Los_Angeles. The three bundled abbreviation sets affect catalog rows, timetz input and named time conversions. Session views require a direct simple-query scan.

Run `cargo build --bin squeal && python3 tests/timezone_views.py` against PostgreSQL 18.7.
The unchanged sysviews.sql passes standalone pg_regress. Compare 94 paired checks covering all 598 names, abbreviation profiles and overrides plus 98 timetz checks and nine wire sessions.
