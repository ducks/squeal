# Session settings

Slice 007i1 implements SET [SESSION|LOCAL], SHOW, RESET and RESET ALL with
per-connection state. Preparation describes SHOW without freezing its value;
SET and RESET validate at execution. Settings do not enter the durable catalog.

Normal SET survives successful commit. Rollback and transaction errors restore
the previous session values. SET LOCAL lasts until transaction completion,
including implicit extended-query cycles. Mixed SET/SET LOCAL retains the last
normal assignment at commit. RESET uses the connection's startup defaults.

Changed reportable values are sent through ParameterStatus before ReadyForQuery,
including abort restoration. Flush does not report intermediate values.
client_min_messages filters notices, never SQL errors.

## Supported values

| Setting | Scope |
| --- | --- |
| client_min_messages | PostgreSQL levels, including debug and info aliases |
| standard_conforming_strings | on by default, [legacy string escapes](LEGACY-STRINGS.md) when off |
| escape_string_warning | on by default, controls warnings for legacy backslash escapes |
| IntervalStyle | postgres, postgres_verbose, sql_standard, iso_8601 |
| TimeZone | UTC, America/Los_Angeles |
| DateStyle | ISO, MDY and Postgres, MDY |
| search_path | public and the default `"$user", public` |

Date/time settings retain session state, but date/time types are not yet
implemented. Search paths are restricted to the existing public table namespace.
Unknown settings fail 42704; recognized unsupported modes fail 0A000.
Savepoints, role/database defaults and unrestricted search paths remain absent.

## Evidence and validation

The [reference audit](SESSION-SETTINGS-AUDIT.md) and
[31 reference conversations](../evidence/milestones/007i1-settings-reference.json)
establish PostgreSQL behavior. These are not upstream Squeal passes.

The unchanged [ActiveRecord probe](../evidence/milestones/007i1-activerecord.json)
now completes its first three SET commands. Its next failure is the IN expression
in pg_type discovery. ActiveRecord qualification remains incomplete. Slice 007i2
tracks generic SQL and actual type catalogs, not canned adapter responses.
The [Ruby client probe](../evidence/milestones/007i1-ruby-client.json) still qualifies.

Validation: 73 Rust tests, six bootstrap tests, 18 settings-wire tests, 17 named
wire tests, 23 extended-wire tests, 378 exact SQL comparisons plus scripts,
14 simple-wire tests, seven transaction tests and 18 storage tests. Formatting
and Clippy pass. The unchanged boolean test passed at
`evidence/runs/1796081228829078158-3716364-squeal/`; cumulative credit stays 2/235.

```sh
nix-shell --run 'make test && make lint && make test-settings-wire && make test-named-wire && make test-extended-wire && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```
