# Text casts in partial index predicates

Slice 011b97 covers the form used by partial indexes in the captured
Discourse dump, including the topic timer predicate at line 33045.

```sql
CREATE UNIQUE INDEX selected ON labels (id)
WHERE enabled AND ((name)::text = 'café'::text);
```

Ordinary and unique btree indexes accept `::text` on direct text or
varchar columns, string literals and NULL. The validator checks the input
type even on empty tables. The existing binder and evaluator handle
conversion and three-valued logic. Only TRUE rows participate. Predicate
size and depth limits and the on-disk representation are unchanged.

Other casts, nested casts, computed inputs and `CAST(x AS text)` syntax
remain outside this slice. The latter returned 42601 in a separate probe.
The validator rejects output conversions that could depend on session
settings. This work does not add expression keys or planner support.

## Reproduce

Inside the project Nix shell with PostgreSQL 18.7 built locally, run

```sh
cargo build --bin squeal
make lint test
python3 tests/index_predicate_text.py
```

The live comparison matched SQLSTATEs and rows for 16 statements and
checked two byte-fragmented COPY operations, including an atomic rejection.
Two Squeal servers restarted against a continuous reference session.
The append layout replayed WAL and the preallocated layout recovered from
checkpoints. The test compares NULL and FALSE exclusions, UTF-8 strings,
case sensitivity, unknown columns, duplicate existing keys, staged batches,
and unique enforcement after restart. No upstream regression or strict dump
credit is claimed.
