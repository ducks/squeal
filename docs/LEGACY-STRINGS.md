# Session string parsing

`standard_conforming_strings` defaults to on. Turning it off gives ordinary
single-quoted strings the same backslash decoding as explicit E-strings.
Doubled quotes and newline continuation still work. The lexer rejects Unicode
string constants in legacy mode with SQLSTATE 0A000 and a detail message.
Unicode identifiers, bit and hexadecimal literals, dollar quotes, explicit
E-strings and bound parameter bytes retain their own rules.

`escape_string_warning` defaults to on. In legacy mode, the first escape in an
ordinary literal normally emits one warning with SQLSTATE 22P06, a hint and
the cursor at the opening quote. A malformed Unicode escape can fail before
that warning. The warning honors `client_min_messages`. Both switches use
transactional SET, SET LOCAL and RESET. Only `standard_conforming_strings`
is reported through ParameterStatus.

All statements in one simple query message use the settings in effect when
the message arrived. A later message sees changes made by the previous one.
Named prepared statements retain their original string mode when a search
path change forces another parse. The scanner emits warnings at Parse time
and avoids repeating them during binding and catalog retries.

## Verification

From the repository root with the pinned PostgreSQL 18.7 reference installed,
run these commands.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/legacy_strings.py && python3 tests/settings_wire.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/string_continuation.py && python3 tests/escape_strings.py && python3 tests/unicode_sql.py && python3 tests/named_wire.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/wire_server.py && python3 tests/extended_wire.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal settings'
TMPDIR=/tmp nix-shell --run 'make lint'
```

All 68 legacy string observations matched the reference. These include 26
statements from the two legacy setting sections in the original `strings.sql`.
The comparison checks values, column names, OIDs, warning and error severity,
SQLSTATE, message, detail, hint, cursor location and string ParameterStatus.
The continuation, E-string and Unicode suites matched 64, 42 and 34 reference
observations. All 19 settings, 18 named, 15 simple and 23 extended wire tests
passed. Strict lint and all nine settings unit tests passed. Running the resulting test binary
with `RUST_MIN_STACK=8388608 target/debug/deps/squeal-63e713cb98c24772` passed
476 server unit tests with six ignored. The executable suffix depends on the
build.

Scope is client SQL in supported sessions. Separate parsing of stored function
bodies and embedded procedural SQL, additional startup options and configurable
`backslash_quote` are outside this slice. No complete upstream file or storage
qualification is claimed.
