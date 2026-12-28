# Grouped views

Temporary views retain their source dependencies inside the session catalog.
Before dropping a primary key, rebind affected views against the proposed
schema. Reject invalidated grouping with the dependent view name and hint.
A view grouping every projected column remains usable without the key.
Mixed permanent and local sources and stored aggregate outputs remain limited.

After cargo build --bin squeal, python3 tests/group_views.py matched 21
observations, python3 tests/group_by.py matched 98 and python3 tests/group_plans.py
matched 12 against PostgreSQL 18.7. Unchanged functional_deps passed in a
focused pg_regress run including UNION, IN and EXECUTE after a key drop.
