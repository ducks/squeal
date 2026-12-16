# Disabled statement timeout

Squeal exposes `statement_timeout` only in its disabled state. `SHOW` returns `0`;
`SET`, `SET SESSION`, `SET LOCAL`, `RESET` and `DEFAULT` use the existing session
setting machinery. The accepted value syntax is an optionally signed decimal
integer consisting entirely of zero digits, with optional ASCII whitespace.

PostgreSQL defines zero as disabling statement cancellation. Squeal currently has
no statement-cancellation timer, so this state describes the executor's actual
behavior. There is no configurable enabled timer or cancellation guarantee in
this slice. All other values fail with SQLSTATE 0A000 before acknowledgement.

This intentionally includes some forms PostgreSQL accepts, such as `0ms` and
`0.0`, as well as enabled deadlines. PostgreSQL's full GUC numeric/unit parser and
its invalid-value error distinctions are not implemented here. These are recorded
compatibility gaps, not successful comparisons. Nonzero startup settings remain
unsupported by the existing startup parameter boundary.

The existing transport deadlines and 30-second database-lock guard are unchanged.
They are separate operational limits; `statement_timeout = 0` does not remove
them. `lock_timeout` remains unsupported because accepting its disabled state
would require reconciling the lock-wait contract. The other timeout settings have
not been added by this slice.

## Qualification

`tests/disabled_timeout.py` compares successful simple and extended-protocol
settings, SHOW results, scope, reset and transaction behavior with PostgreSQL 18.7.
Notice comparison retains SQLSTATE and primary message while excluding
implementation-specific source locations. Other successful frames compare exactly.
Unsupported values are recorded separately against the reference; the Squeal
error must be explicit and leave the session recoverable. Rust tests cover
validation, atomic rejection, canonical zero and absence of ParameterStatus.

Run `make test-settings-wire` inside the Nix shell for settings tests and the
focused reference comparison. Strict dump replay separately establishes how far
the original captured file proceeds; it is never filtered to skip unsupported SQL.

The focused run passes 59 successful comparisons and records six unsupported
cases separately. The strict original dump now accepts line 10 and stops at line
11, `SET lock_timeout = 0`, with SQLSTATE 42704. This is not a full restore pass.
Lint, 249 Rust/22 Python tests, 2,074 SQL comparisons, all wire/transaction tests
and unchanged ActiveRecord operations pass. See
[milestone evidence](../evidence/milestones/011b41-disabled-statement-timeout.json).
