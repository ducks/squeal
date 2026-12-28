# Scalar routines during materialization

A scalar PL/pgSQL body can issue one RAISE NOTICE with a single text
argument before computing its return value. The argument may be a named
text parameter or a supported current_setting call. The notice is evaluated
for every invocation. Strict calls with null inputs still short-circuit.

Named schema SELECT projections can bind functions in the active path.
A materialized view can retain a qualified immutable PL/pgSQL call and
the catalog identity of its function. Creation and refresh bind explicit
dependencies and use a restricted path for routine execution. Ordinary
views with function calls remain outside this scope.

Compare values and notices with python3 tests/routine_maintenance.py.
