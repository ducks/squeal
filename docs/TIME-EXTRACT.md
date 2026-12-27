# Time extraction

EXTRACT on time without time zone returns numeric, with three decimal
places for milliseconds and six for seconds or epoch. date_part returns
double precision. Both accept microseconds, milliseconds, seconds,
minutes, hours and epoch.

The comparison checks fields and values on success and SQLSTATE and
message on errors. PostgreSQL can fold a constant invalid field before
sending RowDescription. Squeal reports that error during evaluation.
