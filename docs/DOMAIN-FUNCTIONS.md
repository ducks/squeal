# Scalar PL/pgSQL functions

The supported scalar body forms are BEGIN RETURN expression; END and
a single declared variable assigned once and returned immediately. The
latter compiles to one expression with a cast to the local type. Both
retain the original body in pg_proc and use typed argument slots.
Trigger bodies continue through their existing interpreter. General
procedural control flow and polymorphic PL/pgSQL remain unsupported.

The SQL routine compiler resolves casts with the catalog type registry
and validates user domain identities during recovery. Integer arrays
can be constructed and compared inside functions. The array_eq binder
uses equal concrete array types after domain coercion.

Run the validation commands in spec 134 inside nix-shell. The PostgreSQL
18.7 comparison covered 25 observations including seven repeated after
restart. The existing SQL function comparison matched 53 observations.
The trigger checks passed both storage tests and 42 exact conversations,
16 SQLSTATE checks and six identity checks.

Running unchanged case.sql against this branch based on e8243db matched
the nested volatile CASE, text domain creation and SQL equality function
definition. The standalone file still differs on query planning and row
order, custom equality operators, integer array domains and concatenation.
Use the standalone command in PSQL-CROSSTAB.md with case as the test name.
