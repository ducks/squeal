# Evaluate FILTER before aggregate inputs

Independent aggregates can count different rows and rejected rows must skip argument evaluation.
Bind a boolean predicate per aggregate, include it in deduplication and apply it before evaluating arguments or sort keys.
Only supported aggregate families accept FILTER. Window aggregates remain unsupported.

Run `cargo build --bin squeal && python3 tests/aggregate_filter.py` against PostgreSQL 18.7.
Compare 24 results including grouped counts, nullable predicates, DISTINCT, ordered collection, errors and guarded division.
