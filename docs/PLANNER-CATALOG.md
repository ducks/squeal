# Expose planner preferences and the PostgreSQL wait event dictionary

Planner switches require transactional visibility and clients use wait event definitions to interpret activity.
Bind plain text columns with C collation, retain planner preferences in session settings and expose the PostgreSQL 18.7 descriptors with their original license.
pg_settings covers planner method switches only. Preferences for unavailable strategies do not change plan selection. Wait event definitions describe the compatibility vocabulary and do not imply runtime instrumentation.

Run `cargo build --bin squeal && python3 tests/planner_catalog.py` against PostgreSQL 18.7.
Compare all wait event descriptors and planner defaults, mutations and rollbacks across 36 checks.
