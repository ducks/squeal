# Statement trigger records

A PL/pgSQL statement trigger can declare a record, assign the first
row returned by SELECT INTO and reference fields in RAISE INFO. Each
assignment replaces the prior descriptor. A SELECT with no rows still
supplies column names and types, with null values.

The supported WITH form has one SELECT and a consumer projecting
to_jsonb of the complete aliased row. The caller executes the parsed
query. Conversion uses the output's actual column names and typed
values, with the existing JSON escaping and JSONB canonical ordering.
The record storage limit is 128 fields and 1 MiB. Existing message
limits apply to both notices and information messages.

Six PL/pgSQL unit tests passed, with one live reference test ignored.
The live PostgreSQL comparison matched all 12 record observations
and all 27 existing TRUNCATE trigger observations. The record test
compares severity, SQLSTATE and message for empty, multi-row and
null-containing inputs. Lint passed.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && RUST_MIN_STACK=8388608 cargo test --bin squeal plpgsql'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo build --bin squeal && python3 tests/record_info.py && python3 tests/truncate_trigger.py'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; make lint'
```

The record interpreter supports linear control flow. Nested record
assignments, STRICT, arbitrary consumers of the CTE, non-scalar JSON
inputs and dynamic SQL in record blocks remain unsupported. COPY
progress counters and statement trigger scheduling are separate work.
