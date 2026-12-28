# Inline references

Column REFERENCES clauses use the existing staged ALTER TABLE implementation.
An omitted target column resolves to the referenced primary key. Integer
widths interoperate, and enum keys compare values of one declared enum type.
An absent label and a referenced deletion identify the offending key in the
error detail. Composite keys, temporary references and explicit inline
referential actions are outside this change.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/inline_foreign_keys.py`
and `python3 tests/foreign_keys.py`. Compare violations, failed creates, self
references, renamed enum values, rollback and restart across WAL layouts.
The unchanged `test_setup enum` run through pg_regress matched all foreign
key diagnostics. Differences remained for constrained enum domains,
polymorphic functions and the final unqualified EXISTS probe.
