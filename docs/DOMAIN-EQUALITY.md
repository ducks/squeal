# Domain equality

CREATE OPERATOR and DROP OPERATOR support binary equality for two matching
public user domains with a boolean function. Scalar equality, simple CASE
and NULLIF pass evaluated operands to the routine. Other operator names,
planner metadata, cross-type resolution and general operator catalog
discovery are outside this slice.

After `cargo build`, `python3 tests/domain_equality.py` compared 20
observations with PostgreSQL, including a function that compares lengths
instead of contents. `make lint test` passed. The unchanged case script
matched in a fresh database, including both transient operators.
