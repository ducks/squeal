# Registered object names

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/reg_aliases.py`
and `python3 tests/regtype_enums.py`. PostgreSQL 18.7 pg_regress with
`--use-existing regproc` passed the unchanged SQL and expected output against
an empty Squeal database. No setup scripts were needed.

The paired tests matched 38 alias observations, 61 regtype and enum comparisons
and 14 catalog protocol conversations in `tests/catalog_cases.py`. The alias
test compares SQLSTATE on errors, column names, types and values on success,
and prepared binary and text round trips. For some failed lookups Squeal sends
a row descriptor before the execution error.

Role and namespace names come from the statement catalog snapshot. Signature
lookup covers the registered built-in signatures, user functions, selected
integer and floating-point operators and simple argument lists. Collation
lookup covers default, C and POSIX. Text search aliases register simple.
Qualified non-default schemas, nested modifiers inside signatures, additional
PostgreSQL built-ins and alias arrays remain incomplete.
