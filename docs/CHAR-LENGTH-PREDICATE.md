# Character length in partial indexes

Slice 011b109 binds `char_length(text)` to PostgreSQL procedure OID 1381.
The int4 result counts Unicode scalar values, including combining marks
and trailing spaces. SQL NULL yields NULL. The scalar accepts text,
varchar, name and internal "char" inputs. An unknown parameter infers text.

PostgreSQL also has a bpchar overload. A regproc lookup by name reports
42725 for ambiguity, and 1381 displays as `pg_catalog.char_length`.
The bpchar overload itself remains unsupported.

Ordinary and unique partial index predicates accept calls on direct text
and varchar columns. Computed arguments, parameters and other types
remain unsupported there. The captured topic custom fields index uses

```sql
CREATE INDEX topic_custom_fields_value_key_idx ON public.topic_custom_fields
USING btree (value, name)
WHERE ((value IS NOT NULL) AND (char_length(value) < 400));
```

## Reproduce

Run inside the project Nix shell with the local PostgreSQL 18.7 reference.

```sh
cargo build --bin squeal
make lint test
python3 tests/char_length.py
```

The live test compares 24 statements, two prepared conversations with
text and binary results, and a fragmented COPY. It exercises empty,
NULL and multibyte values, including 399, 400 and 401 character inputs.
After restart, the captured predicate retained positions 4, 1 and 6 in
PostgreSQL order on both append WAL and preallocated checkpoint paths.
A unique partial index rejected duplicate names at 399 characters and
accepted them at 400. A second ordinary index checked varchar membership.
The upstream regression schedule and unchanged replay are separate checks.
