# Named series targets

The named relation resolver preserves qualified series CTAS and addresses
existing scoped tables with their original schema. An ordinary relation
already occupying the same name blocks CTAS.

cargo build --bin squeal followed by python3 tests/scoped_ctas.py matched
21 checks including a collision and restart. python3 tests/named_relations.py
matched 41 and python3 tests/ctas_functions.py matched 17. Default privilege
support remains limited to the supported CTAS and role operations.
