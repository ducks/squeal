# Real Ruby pg baseline

This probe uses the actual pg gem against two fresh local processes: the pinned
reference PostgreSQL server and Squeal. It compares supported simple-query results,
field OIDs, NULLs, transaction state, commit/rollback and SQL-error recovery.
It then calls exec_params with real parameters, without substituting a simple
query. A new connection tests server availability separately from session recovery.

Run from the repository root after building Squeal and the reference tools, with
Ruby and the pg gem available in the process environment:

```sh
nix-shell --run 'cargo build && python3 tests/ruby_client_probe.py --diagnostic'
nix-shell --run 'python3 tests/ruby_client_probe.py'
```

On this workstation the already-installed Discourse toolchain can be supplied
without booting the app:

```sh
nix-shell --run '~/discourse/bin/discourse-env python3 tests/ruby_client_probe.py --diagnostic'
nix-shell --run '~/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

The wrapper is a local environment convenience, not a reproducible dependency
pin. Reports retain Ruby, pg and client libpq versions, the Squeal revision/dirty
state and binary hash. They check reference server version 18.7 but do not repeat
the regression runner's full source-archive verification. Results are application
client evidence and grant zero unchanged-upstream-test credit.

Diagnostic mode exits successfully only when baseline checks complete and the
extended call either works or encounters the specifically recognized unsupported
protocol rejection. The report still says qualified=false when extended execution
is unavailable. Normal mode exits nonzero for that gap. Unexpected exceptions,
result mismatches, server crashes and timeouts fail in either mode. Processes
and temporary data directories are cleaned up; reports and logs remain under
evidence/runs. No existing database or container is used.

This does not establish ActiveRecord compatibility, named preparation, portal
suspension, binary parameters, cancellation, authentication or remote readiness.
The [protocol audit](CLIENT-COMPATIBILITY-AUDIT.md) explains why the next slice
needs typed parameters and a nonexecuting binding/description interface before
implementing the extended-query state machine and its transaction boundaries.

## Measured baseline, 2026-11-29

Using the workstation wrapper, Ruby 4.0.9, pg 1.7.0 and libpq 18.6 completed
the simple-query, UTF8, typed NULL, transaction and recovery probes on both
reference PostgreSQL 18.7 and Squeal. Reference exec_params succeeded. Squeal
rejected it fatally and closed the connection; a separate fresh connection worked.
The actual driver raised PG::ConnectionBad without a structured PGresult, so the
report retains its observed message and leaves SQLSTATE/severity null rather than
inferring those fields from text.

Diagnostic mode exited 0 at
evidence/runs/1795983174954940028-1528347-ruby-client/report.json.
Normal qualification exited 1 at
evidence/runs/1795983182167265087-1529282-ruby-client/report.json.
Both report diagnostic_completed=true and qualified=false. These are pre-commit
working-tree runs. The baseline measurement slice is complete; the client
compatibility gate is not. `nix-shell --run 'make test && make lint'` also passed
18 Rust tests, six bootstrap tests, specification checks, formatting and Clippy.
