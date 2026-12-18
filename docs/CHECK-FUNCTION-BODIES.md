# Routine body validation setting

Slice 011b52 is qualified. check_function_bodies defaults to on and stores
a real session boolean. SHOW and set_config return canonical on/off values; SET,
SET LOCAL, RESET and rollback use the existing transactional settings state.
This setting is not a ParameterStatus field in PostgreSQL and is not advertised
as one by Squeal.

Parsing follows PostgreSQL parse_bool rather than SQL boolean input coercion:
true/false, yes/no, on/off, 1/0 and unambiguous prefixes are case-insensitive.
Whitespace within a quoted value is not trimmed; invalid input produces 22023
with the Boolean-value diagnostic. Failed assignments leave the prior value intact.

PostgreSQL uses the setting to control routine body checks during creation.
Squeal does not yet support user-defined routine creation or execution. Both on
and off continue to reject CREATE FUNCTION; accepting the setting does not
acknowledge or install a routine. The eventual routine implementation must use
this stored setting when deciding which body checks occur at creation time.

Real PostgreSQL/Squeal qualification is in tests/check_function_bodies.py.
The focused run passes 93 comparisons, with two separate unsupported-routine
rejection cases. All 271 Rust and 22 Python tests pass; 2,074 SQL comparisons and all wire/transaction/ActiveRecord regressions pass. The unchanged dump now stops at line 18 on xmloption. Full restore
and actual Discourse boot remain unqualified.
