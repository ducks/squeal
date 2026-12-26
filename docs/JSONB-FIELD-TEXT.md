# JSONB object fields as text

Slice 011b104 binds `jsonb ->> text` as a text result. The right operand
may be varchar, a string literal or an inferred text parameter. Explicit
casts on both operands work in the captured notification predicate.

```sql
SELECT data::jsonb ->> 'display_username'::text
FROM notifications
WHERE (((data)::jsonb ->> 'display_username'::text) IS NOT NULL);
```

Field lookup uses the existing normalized key order and duplicate-key
policy. A string returns its decoded contents. Numeric values, booleans,
arrays and objects use the canonical JSONB renderer. SQL NULL arguments,
non-object roots, missing keys and JSON null values yield SQL NULL.

Integer array subscripts, the json overload, JSONB-valued extraction and
path operators remain unsupported. This slice covers expressions and
stored predicate parsing. Index maintenance is separate.

## Reproduce

Run in the project Nix shell with the PostgreSQL 18.7 reference installed.

```sh
cargo build --bin squeal
make lint test
python3 tests/jsonb_field_text.py
```

The 44 SQL cases matched rows and SQLSTATEs. One known error timing
difference remains. For an invalid constant varchar cast to JSONB, both
engines return 22P02. PostgreSQL fails before RowDescription and Squeal
sends it first. The probe records this difference. The other 43 cases
matched result metadata as well. Ten prepared conversations compared
backend frames in both text and binary formats, including inferred
parameter types. No upstream regression or dump replay credit is claimed.
