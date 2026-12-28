# Session time conversion

For time with time zone, AT LOCAL and timezone(value) use the current
session zone. AT TIME ZONE accepts a supported text zone or an interval.
POSIX names such as UTC+10 count westward. Interval offsets count eastward.
Results wrap into one day and preserve microseconds.

The current_setting function supports TimeZone. Pretty pg_get_viewdef
supports direct projections with a literal view name and true, one
unaliased public table, plain attributes, zone operations and simple
ordering. More complex view definitions remain unsupported.

Run `python3 tests/time_zones.py` after building the native server.

The comparison matched 49 observations, including session changes and
rollback, interval offsets in two display styles and ordered TABLE reads.
The latter use the same SELECT path as a star projection. The unchanged
timetz regression matched in isolation after adding these operations.
