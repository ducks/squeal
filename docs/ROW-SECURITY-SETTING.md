# Row-security configuration

Slice 011b54 is qualified. row_security defaults to on and stores a real
session boolean, with canonical on/off reporting. SET, SET LOCAL, set_config,
commit, rollback and reset use the existing settings state. Boolean aliases and
invalid-value diagnostics share the check_function_bodies parsing branch.

This is not row-level security implementation. Squeal currently has no supported
policy creation or RLS enable/force operation. Those commands remain rejected in
both setting modes; ordinary table data remains unchanged and readable. No policy
is installed or silently bypassed. Authentication, authorization, roles and policy
enforcement remain separate requirements before exposing a production service.

In PostgreSQL, off does not mean bypass policies. A non-exempt user whose query
would be affected by a policy gets 42501. The reference-only section of
tests/row_security.py checks filtered reads with on and errors with off under a
restricted role. Those results receive no Squeal compatibility credit. Future
policy enforcement must consume this setting and preserve that fail-closed rule.

The focused run passes 99 comparisons and six policy-DDL rejection checks.
All 271 Rust and 22 Python tests pass; 2,074 SQL comparisons and all wire/transaction/ActiveRecord checks pass. The unchanged
dump clears the settings preamble and stops at line 26 on CREATE SCHEMA. The real Discourse demo remains unqualified.
