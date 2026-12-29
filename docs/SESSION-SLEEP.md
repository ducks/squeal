# Session waits

Slice 411 handles one standalone pg_sleep call with a literal or double
precision parameter. The session waits on a Tokio timer until the requested
duration or statement deadline. Null input returns null and successful waits
return void. Compound expressions, unrepresentable durations and explicit
client cancel requests during the wait are outside this check.

Run `TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/session_sleep.py'`
to compare PostgreSQL 18.7 frames, timing and timeout recovery.
All ten comparisons passed, including a measured 40 ms wait and SQLSTATE 57014.
